use minicode_connection::link::ConnectInfo;
use minicode_connection::minicode_protocol::Topic;
use minicode_connection::minicode_protocol::automations::RemindersList;
use minicode_connection::minicode_protocol::backend::ClientDocumentGet;
use minicode_connection::minicode_protocol::sessions::SessionsListTopic;
use serde_json::json;

use super::*;
use crate::support::mock_fault::FaultControl;
use crate::support::{node_missing, serve};

#[gpui::test]
fn reminders_go_out_while_the_workspace_document_is_still_unanswered(cx: &mut TestAppContext) {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return;
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("demo");
    let faults = FaultControl::open(runtime.handle(), &server);
    faults.send(json!({ "action": "hold", "method": ClientDocumentGet::NAME }));
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let mut flow = start(cx, runtime.handle().clone(), source);
    flow.until_sent(ClientDocumentGet::NAME, 1);
    flow.until_sent(RemindersList::NAME, 1);
    flow.workspace.read_with(flow.cx, |workspace, _| {
        assert_eq!(
            workspace.restore,
            super::super::Restore::Waiting,
            "the document is still held, so reminders did not wait for it"
        );
    });
    faults.send(json!({ "action": "release", "method": ClientDocumentGet::NAME }));
}

fn saved_session_tab(root: &std::path::Path) {
    let row = serde_json::from_value(json!({
        "id": "session-2", "projectId": "saved-project", "revision": 1, "status": "idle",
        "createdAt": 0, "updatedAt": 0, "title": "Saved title", "harness": "claude",
        "cwd": "/synthetic/saved", "model": "", "runtimeMode": "supervised"
    }))
    .expect("a saved summary");
    let mut settings = DeviceSettings::load(root);
    super::super::snapshot::save(
        &super::super::Decks::first_tab("session-2"),
        super::super::snapshot::Docks {
            terminals: &[],
            last_side: None,
        },
        &[super::super::snapshot::stub(&row)],
        "/synthetic/saved",
        &Vec::new(),
        &mut settings,
    )
    .expect("the saved workspace snapshot");
}

#[gpui::test]
fn a_saved_tab_draws_at_once_and_its_session_opens_before_any_session_list_arrives(
    cx: &mut TestAppContext,
) {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return;
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("demo");
    let faults = FaultControl::open(runtime.handle(), &server);
    faults.send(json!({ "action": "hold", "topic": SessionsListTopic::NAME }));
    let data = tempfile::tempdir().expect("a temporary data root");
    saved_session_tab(data.path());
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let mut flow = start_in(cx, runtime.handle().clone(), source, data);
    assert_eq!(
        flow.workspace.read_with(flow.cx, |workspace, _| workspace
            .decks
            .active_session()
            .map(str::to_owned)),
        Some("session-2".to_owned()),
        "the saved tab is restored as the workspace is built"
    );
    let drawn = flow.cx.update(|window, cx| {
        minicode_ui::locator::start_locating(cx);
        let frame = minicode_ui::locator::fresh_frame(window, cx);
        minicode_ui::locator::find(
            &frame,
            &minicode_ui::locator::Find::Id("title-tabs-tab-0".into()),
            None,
        )
        .map(|located| located.label.to_string())
    });
    assert!(
        drawn
            .as_deref()
            .is_some_and(|label| label.contains("Saved title")),
        "the first frame draws the saved tab with its saved title: {drawn:?}"
    );
    flow.until("the saved session mounts", |workspace, cx| {
        workspace
            .open
            .as_ref()
            .filter(|view| view.read(cx).row_id() == "session-2")
            .map(|_| ())
    });
    flow.workspace.read_with(flow.cx, |workspace, _| {
        assert_eq!(
            workspace.sessions.rows().count(),
            0,
            "every session list is still held"
        );
        assert_ne!(workspace.restore, super::super::Restore::Applied);
    });
    faults.send(json!({ "action": "release", "topic": SessionsListTopic::NAME }));
    flow.until(
        "the restore reconciles with the live lists",
        |workspace, _| {
            (workspace.restore == super::super::Restore::Applied
                && workspace.sessions.rows().any(|row| row.id == "session-2"))
            .then_some(())
        },
    );
    flow.workspace.read_with(flow.cx, |workspace, _| {
        assert_eq!(workspace.decks.active_session(), Some("session-2"));
    });
}

#[gpui::test]
fn this_computers_saved_lists_draw_before_the_live_lists_and_resume_from_their_rows(
    cx: &mut TestAppContext,
) {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return;
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("demo");
    let faults = FaultControl::open(runtime.handle(), &server);
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let saved = {
        let mut first = start(cx, runtime.handle().clone(), source.clone());
        first.until("the first run's lists are live", |workspace, _| {
            (workspace.sessions.is_loaded() && workspace.environment_id.is_some()).then_some(())
        });
        first.workspace.read_with(first.cx, |workspace, _| {
            serde_json::to_vec(&workspace.saved_lists(super::super::remote_lists::LOCAL_KEY))
                .expect("this computer's lists encode")
        })
    };
    let data = tempfile::tempdir().expect("a temporary data root");
    let directory = super::super::remote_lists::directory_in(&data.path().join("cache"))
        .expect("the namespace names a saved-lists directory");
    std::fs::create_dir_all(&directory).expect("the saved-lists directory");
    std::fs::write(super::super::remote_lists::local_file(&directory), saved)
        .expect("this computer's saved lists");
    faults.send(json!({ "action": "hold", "topic": SessionsListTopic::NAME }));
    let ahead = super::super::local_lists::read_ahead(data.path()).expect("a saved-lists path");
    cx.update(|cx| cx.set_global(ahead));
    let mut flow = start_in(cx, runtime.handle().clone(), source, data);
    flow.until(
        "the saved rows draw while every live list is held",
        |workspace, _| {
            (workspace.sessions.rows().next().is_some() && !workspace.sessions.is_loaded())
                .then_some(())
        },
    );
    flow.until_sent("\"known\"", 1);
    faults.send(json!({ "action": "release", "topic": SessionsListTopic::NAME }));
    flow.until("the live lists replace the saved ones", |workspace, _| {
        workspace.sessions.is_loaded().then_some(())
    });
}
