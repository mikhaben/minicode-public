mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use minicode_connection::link::{
    CommandError, ConnectInfo, ConnectRefusal, HeldSessions, InfoError, InfoFuture, Link,
    MachineStatus, RefusalReason,
};
use minicode_connection::loopback_port;
use minicode_connection::minicode_client::{ClientOptions, Step};
use minicode_connection::minicode_protocol::backend::NoParams;
use minicode_connection::minicode_protocol::remote::MachinesTopic;
use minicode_connection::minicode_protocol::sessions::{
    CommandReceipt, HostSessionSummary, ProjectsList, ProjectsListParams, SessionCreateParams,
    SessionDeleteParams, SessionUpdateParams, SessionsCreate, SessionsDelete, SessionsListEvent,
    SessionsListParams, SessionsListSnapshot, SessionsListTopic, SessionsUpdate,
};
use serde_json::json;
use support::flow::{WAIT, observed, until_failed, until_open, until_sent};
use support::proxy::Proxy;
use support::{node_missing, options, serve};
use tokio::runtime::Handle;
use tokio::time::timeout;

const MOCK_REMOTE: &str = "mock-remote";

async fn first_session(link: &Link) -> (String, HostSessionSummary) {
    let projects = timeout(
        WAIT,
        link.request::<ProjectsList>(ProjectsListParams::default()),
    )
    .await
    .expect("projects.list answers")
    .expect("projects.list");
    let project = projects
        .first()
        .expect("the demo scenario has a project")
        .id
        .clone();
    let mut list = link
        .subscribe::<SessionsListTopic>(list_params(&project))
        .expect("subscribe");
    match next(&mut list).await {
        Step::Snapshot {
            data: SessionsListSnapshot::List(rows),
            ..
        } => (project, rows.into_iter().next().expect("a demo session")),
        other => panic!("expected a sessions.list snapshot, got {other:?}"),
    }
}

fn list_params(project_id: &str) -> SessionsListParams {
    SessionsListParams {
        project_id: project_id.to_owned(),
        accept_unchanged: None,
        filter: None,
        app: None,
        known: None,
    }
}

fn rename(project_id: &str, session_id: &str, title: &str) -> SessionUpdateParams {
    serde_json::from_value(
        json!({ "projectId": project_id, "sessionId": session_id, "title": title }),
    )
    .expect("update params")
}

async fn next(
    subscription: &mut minicode_connection::link::LinkSubscription<SessionsListTopic>,
) -> Step<SessionsListTopic> {
    timeout(WAIT, subscription.next())
        .await
        .expect("a step arrives")
        .expect("the subscription goes on")
        .expect("the step decodes")
}

fn mock_link(proxy: &Proxy, ticket: &str, options: ClientOptions) -> Link {
    let info = ConnectInfo {
        url: proxy.url(),
        ticket: ticket.to_owned(),
    };
    Link::spawn(&Handle::current(), Arc::new(info), options)
}

fn list_opens(sent: &support::flow::Sent, project: &str) -> Vec<serde_json::Value> {
    sent.frames
        .lock()
        .expect("sent frames")
        .iter()
        .filter_map(|frame| serde_json::from_str::<serde_json::Value>(frame).ok())
        .filter(|frame| {
            frame["topic"] == "sessions.list" && frame["params"]["projectId"] == project
        })
        .collect()
}

fn known_ids(open: &serde_json::Value) -> Option<Vec<String>> {
    open["params"]["known"].as_array().map(|known| {
        let mut ids = known
            .iter()
            .map(|held| held["id"].as_str().expect("a known id").to_owned())
            .collect::<Vec<_>>();
        ids.sort();
        ids
    })
}

struct Refusing(RefusalReason);

impl minicode_connection::link::ConnectInfoSource for Refusing {
    fn connect_info(&self) -> InfoFuture {
        let refusal = ConnectRefusal {
            reason: self.0,
            message: "the local backend speaks a newer protocol".into(),
        };
        Box::pin(async move { Err(InfoError::Refused(refusal)) })
    }
}

struct RefusingUntilUpdated {
    updated: AtomicBool,
    info: ConnectInfo,
}

impl minicode_connection::link::ConnectInfoSource for RefusingUntilUpdated {
    fn connect_info(&self) -> InfoFuture {
        if self.updated.load(Ordering::SeqCst) {
            let info = self.info.clone();
            return Box::pin(async move { Ok(info) });
        }
        Refusing(RefusalReason::AppOutdated).connect_info()
    }
}

mod connection {
    mod link {
        use super::super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_dropped_connection_redials_and_resumes_from_the_last_cursor() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let proxy = Proxy::start(loopback_port(&server.url).expect("mock port")).await;
            let (options, sent) = observed(options());
            let link = mock_link(&proxy, &server.ticket, options);
            let (project, session) = first_session(&link).await;
            let mut list = link
                .subscribe::<SessionsListTopic>(list_params(&project))
                .expect("subscribe");
            let cursor = match next(&mut list).await {
                Step::Snapshot { cursor, .. } => cursor,
                other => panic!("expected a snapshot, got {other:?}"),
            };

            proxy.sever().await;
            let mut seen = link.status();
            seen = timeout(WAIT, link.status_changed(&seen))
                .await
                .expect("status moves");
            assert!(
                matches!(seen, MachineStatus::Reconnecting { attempt: 1, .. }),
                "{seen:?}"
            );
            until_open(&link).await;

            assert!(
                matches!(next(&mut list).await, Step::Snapshot { .. }),
                "a resubscription answers with a snapshot"
            );
            let resumed = sent
                .frames
                .lock()
                .expect("sent frames")
                .iter()
                .rfind(|frame| frame.contains("\"sessions.list\"") && frame.contains(&project))
                .cloned()
                .expect("a resubscription frame");
            assert!(
                resumed.contains(&format!("\"cursor\":\"{cursor}\"")),
                "{resumed}"
            );

            timeout(
                WAIT,
                link.request::<SessionsUpdate>(rename(
                    &project,
                    &session.id,
                    "Renamed after redial",
                )),
            )
            .await
            .expect("the rename answers")
            .expect("rename");
            match next(&mut list).await {
                Step::Event {
                    data: SessionsListEvent::Upsert { session: row },
                    ..
                } => assert_eq!(
                    (row.id.as_str(), row.title.as_str()),
                    (session.id.as_str(), "Renamed after redial")
                ),
                other => panic!("expected the rename as an event, got {other:?}"),
            }
            link.close();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_command_in_flight_at_a_drop_is_uncertain_until_retried() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let proxy = Proxy::start(loopback_port(&server.url).expect("mock port")).await;
            let (options, sent) = observed(options());
            let link = mock_link(&proxy, &server.ticket, options);
            let (project, session) = first_session(&link).await;

            proxy.hold_answers(true);
            let sending = tokio::spawn({
                let (link, project, id) = (link.clone(), project.clone(), session.id.clone());
                async move {
                    link.request::<SessionsUpdate>(rename(&project, &id, "Lost answer"))
                        .await
                }
            });
            until_sent(&sent, "\"commandId\"").await;
            proxy.sever().await;
            proxy.hold_answers(false);
            let command_id = match timeout(WAIT, sending)
                .await
                .expect("the command settles")
                .expect("joined")
            {
                Err(CommandError::Uncertain { command_id }) => command_id,
                other => panic!("expected an uncertain command, got {other:?}"),
            };
            let uncertain = link.uncertain();
            assert_eq!(uncertain.len(), 1);
            assert_eq!(
                (
                    uncertain[0].command_id.as_str(),
                    uncertain[0].method.as_str()
                ),
                (command_id.as_str(), "sessions.update")
            );

            until_open(&link).await;
            let retried = timeout(WAIT, link.retry::<SessionsUpdate>(&command_id))
                .await
                .expect("the retry answers")
                .expect("retry");
            assert_eq!(retried.session.title, "Lost answer");
            assert!(link.uncertain().is_empty());
            assert!(matches!(
                link.retry::<SessionsUpdate>(&command_id).await,
                Err(CommandError::NotUncertain(_))
            ));
            link.close();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_bridged_link_reaches_the_mock_remote_and_retries_there() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let proxy = Proxy::start(loopback_port(&server.url).expect("mock port")).await;
            let (options, sent) = observed(options());
            let link = mock_link(&proxy, &server.ticket, options);
            let remote = link.bridged(MOCK_REMOTE);
            let project_ids = |link: Link| async move {
                timeout(
                    WAIT,
                    link.request::<ProjectsList>(ProjectsListParams::default()),
                )
                .await
                .expect("projects.list answers")
                .expect("projects.list")
                .into_iter()
                .map(|project| project.id)
                .collect::<Vec<_>>()
            };
            let local_projects = project_ids(link.clone()).await;
            let remote_projects = project_ids(remote.clone()).await;
            assert!(!remote_projects.is_empty());
            assert!(
                remote_projects
                    .iter()
                    .all(|id| !local_projects.contains(id)),
                "local {local_projects:?}, remote {remote_projects:?}"
            );
            assert!(
                sent.frames
                    .lock()
                    .expect("sent frames")
                    .iter()
                    .any(|frame| {
                        frame.contains("\"projects.list\"")
                            && frame.contains(&format!("\"env\":\"{MOCK_REMOTE}\""))
                    })
            );

            let (project, session) = first_session(&remote).await;
            assert!(remote_projects.contains(&project));
            proxy.hold_answers(true);
            let sending = tokio::spawn({
                let (remote, project, id) = (remote.clone(), project.clone(), session.id.clone());
                async move {
                    remote
                        .request::<SessionsUpdate>(rename(&project, &id, "Renamed on the remote"))
                        .await
                }
            });
            until_sent(&sent, "Renamed on the remote").await;
            proxy.sever().await;
            proxy.hold_answers(false);
            let command_id = match timeout(WAIT, sending)
                .await
                .expect("the command settles")
                .expect("joined")
            {
                Err(CommandError::Uncertain { command_id }) => command_id,
                other => panic!("expected an uncertain command, got {other:?}"),
            };
            assert!(link.uncertain().is_empty(), "the local machine has none");
            let uncertain = remote.uncertain();
            assert_eq!(uncertain.len(), 1);
            assert_eq!(uncertain[0].env.as_deref(), Some(MOCK_REMOTE));

            until_open(&link).await;
            let retried = timeout(WAIT, link.retry::<SessionsUpdate>(&command_id))
                .await
                .expect("the retry answers")
                .expect("the retry reaches the remote");
            assert_eq!(retried.session.title, "Renamed on the remote");
            let mut list = remote
                .subscribe::<SessionsListTopic>(list_params(&project))
                .expect("subscribe");
            match next(&mut list).await {
                Step::Snapshot {
                    data: SessionsListSnapshot::List(rows),
                    ..
                } => assert!(
                    rows.iter()
                        .any(|row| row.id == session.id && row.title == "Renamed on the remote")
                ),
                other => panic!("expected a sessions.list snapshot, got {other:?}"),
            }
            link.close();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_list_follow_reopens_naming_the_rows_it_holds_at_the_reopen() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let port = loopback_port(&server.url).expect("mock port");
            let proxy = Proxy::start(port).await;
            let (options, sent) = observed(options());
            let link = mock_link(&proxy, &server.ticket, options);
            let control = Link::spawn(
                &Handle::current(),
                Arc::new(ConnectInfo {
                    url: server.url.clone(),
                    ticket: server.ticket.clone(),
                }),
                support::options(),
            );
            let (project, _) = first_session(&link).await;
            let mut list =
                link.subscribe_reopening(HeldSessions::default().reopening(list_params(&project)));
            let mut rows = match next(&mut list).await {
                Step::Snapshot {
                    data: SessionsListSnapshot::List(rows),
                    ..
                } => rows.into_iter().map(|row| row.id).collect::<Vec<_>>(),
                other => panic!("expected the first list, got {other:?}"),
            };
            assert_eq!(known_ids(&list_opens(&sent, &project)[1]), None);
            let created: CommandReceipt = timeout(
                WAIT,
                control.request::<SessionsCreate>(
                    serde_json::from_value::<SessionCreateParams>(json!({
                        "projectId": project, "harness": "claude",
                        "model": "claude:sonnet-5", "runtimeMode": "supervised",
                    }))
                    .expect("create params"),
                ),
            )
            .await
            .expect("sessions.create answers")
            .expect("sessions.create");
            loop {
                if let Step::Event {
                    data: SessionsListEvent::Upsert { session },
                    ..
                } = next(&mut list).await
                    && session.id == created.session_id
                {
                    break;
                }
            }
            let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("a port to refuse")
                .local_addr()
                .expect("its address")
                .port();
            proxy.point_at(closed);
            proxy.sever().await;
            timeout(
                WAIT,
                control.request::<SessionsDelete>(SessionDeleteParams {
                    project_id: project.clone(),
                    session_id: created.session_id.clone(),
                    app: None,
                }),
            )
            .await
            .expect("sessions.delete answers")
            .expect("sessions.delete");
            proxy.point_at(port);
            let listed = match next(&mut list).await {
                Step::Snapshot {
                    data: SessionsListSnapshot::List(rows),
                    ..
                } => rows,
                other => panic!("expected the reopened list, got {other:?}"),
            };
            assert!(
                listed.iter().all(|row| row.id != created.session_id),
                "the session deleted while the link was down is gone after the reopen"
            );
            let opens = list_opens(&sent, &project);
            assert_eq!(
                opens.len(),
                3,
                "first_session's list, then this follow's two opens: {opens:?}"
            );
            rows.push(created.session_id.clone());
            rows.sort();
            assert_eq!(
                known_ids(&opens[2]),
                Some(rows),
                "the reopen names every row held then, the live-event row included"
            );
            link.close();
            control.close();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_bridged_list_follow_sends_known_only_for_its_machines_current_build() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let (options, sent) = observed(options());
            let link = Link::spawn(
                &Handle::current(),
                Arc::new(ConnectInfo {
                    url: server.url.clone(),
                    ticket: server.ticket.clone(),
                }),
                options,
            );
            let mut machines = link
                .subscribe::<MachinesTopic>(NoParams {})
                .expect("machine index");
            let build = match timeout(WAIT, machines.next())
                .await
                .expect("machine snapshot")
                .expect("a step")
                .expect("decoded")
            {
                Step::Snapshot { data, .. } => data
                    .into_iter()
                    .find(|machine| machine.environment_id == MOCK_REMOTE)
                    .and_then(|machine| machine.build)
                    .expect("the connected remote lists its build"),
                other => panic!("expected the machine list, got {other:?}"),
            };
            let remote = link.bridged(MOCK_REMOTE);
            let project = timeout(
                WAIT,
                remote.request::<ProjectsList>(ProjectsListParams::default()),
            )
            .await
            .expect("projects.list answers")
            .expect("projects.list")
            .first()
            .expect("the remote has a project")
            .id
            .clone();
            let held = [("held-row".to_owned(), 1)];
            for (rows_from, sends_known) in [("an-earlier-build".to_owned(), false), (build, true)]
            {
                let mut list = remote.subscribe_reopening(
                    HeldSessions::seeded(Some(rows_from.clone()), held.clone())
                        .reopening(list_params(&project)),
                );
                assert!(matches!(next(&mut list).await, Step::Snapshot { .. }));
                let open = list_opens(&sent, &project)
                    .pop()
                    .expect("the bridged list open");
                assert_eq!(open["env"], MOCK_REMOTE);
                assert_eq!(
                    known_ids(&open).is_some(),
                    sends_known,
                    "rows from build {rows_from}: {open}"
                );
            }
            link.close();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_wrong_ticket_fails_unpaired_and_never_redials() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let proxy = Proxy::start(loopback_port(&server.url).expect("mock port")).await;
            let link = mock_link(&proxy, &format!("{}0", server.ticket), options());
            let (reason, _) = until_failed(&link).await;
            assert_eq!(reason, "unpaired");
            assert!(matches!(
                link.request::<ProjectsList>(ProjectsListParams::default()).await,
                Err(CommandError::Failed { reason, .. }) if reason == "unpaired"
            ));
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_refused_connect_info_fails_with_its_reason() {
            let link = Link::spawn(
                &Handle::current(),
                Arc::new(Refusing(RefusalReason::AppOutdated)),
                options(),
            );
            let (reason, message) = until_failed(&link).await;
            assert_eq!(reason, "app_outdated");
            assert!(message.contains("newer protocol"), "{message}");
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_redial_after_a_failure_reconnects_and_keeps_waiting_subscriptions() {
            if node_missing() {
                eprintln!("skipped: node is not on PATH, so the mock server cannot start");
                return;
            }
            let server = serve("demo");
            let source = Arc::new(RefusingUntilUpdated {
                updated: AtomicBool::new(false),
                info: ConnectInfo {
                    url: server.url.clone(),
                    ticket: server.ticket.clone(),
                },
            });
            let link = Link::spawn(&Handle::current(), source.clone(), options());
            until_failed(&link).await;
            let mut projects = link
                .subscribe::<SessionsListTopic>(list_params("p-unknown"))
                .expect("subscribe");
            assert!(matches!(
                link.request::<ProjectsList>(ProjectsListParams::default()).await,
                Err(CommandError::Failed { reason, .. }) if reason == "app_outdated"
            ));

            source.updated.store(true, Ordering::SeqCst);
            let failed = link.status();
            link.redial();
            timeout(WAIT, link.status_changed(&failed))
                .await
                .expect("the redial leaves the failure");
            until_open(&link).await;
            let listed = timeout(
                WAIT,
                link.request::<ProjectsList>(ProjectsListParams::default()),
            )
            .await
            .expect("projects.list answers")
            .expect("projects.list after the redial");
            assert!(!listed.is_empty());
            assert!(
                timeout(WAIT, projects.next())
                    .await
                    .expect("the waiting subscription answers")
                    .is_some(),
                "the subscription made while failed follows the redial"
            );
            link.close();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn closing_a_failed_link_ends_its_waiting_subscriptions() {
            let link = Link::spawn(
                &Handle::current(),
                Arc::new(Refusing(RefusalReason::AppOutdated)),
                options(),
            );
            until_failed(&link).await;
            let mut list = link
                .subscribe::<SessionsListTopic>(list_params("p"))
                .expect("subscribe");
            link.close();
            assert!(matches!(
                timeout(WAIT, list.next()).await.expect("the subscription ends"),
                Some(Err(CommandError::Failed { reason, .. })) if reason == "closed"
            ));
        }
    }
}
