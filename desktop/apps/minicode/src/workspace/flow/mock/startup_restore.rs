use super::journeys::click;
use super::*;
use crate::support::mock_fault::FaultControl;
use crate::workspace::{Restore, snapshot};

const DOCUMENT: &str = "session-rich";
const SAVED_ACTIVE: &str = "agent-parent";
const RUN: &str = "auto-release";
const ORDINARY: &str = "agent-parent";

const SAVED_TABS: &str = r#"{"tabs":[
{"kind":"session","id":"deck-rich","layout":{"type":"leaf","id":"session-rich"},"focusedId":"session-rich","editorPanes":[],"agent":true},
{"kind":"session","id":"deck-parent","layout":{"type":"leaf","id":"agent-parent"},"focusedId":"agent-parent","editorPanes":[],"agent":true}
],"activeTabId":"deck-parent","projectCwd":"~","projectTerminals":[],"sessions":[]}"#;

const SAVED_DRAFT: &str = "draft-saved";
const SAVED_DRAFT_TAB: &str = "deck-draft";

const SAVED_TABS_WITH_A_NEW_CHAT: &str = r#"{"tabs":[
{"kind":"session","id":"deck-rich","layout":{"type":"leaf","id":"session-rich"},"focusedId":"session-rich","editorPanes":[],"agent":true},
{"kind":"session","id":"deck-draft","layout":{"type":"leaf","id":"draft-saved"},"focusedId":"draft-saved","editorPanes":[],"agent":true},
{"kind":"session","id":"deck-parent","layout":{"type":"leaf","id":"agent-parent"},"focusedId":"agent-parent","editorPanes":[],"agent":true}
],"activeTabId":"deck-parent","projectCwd":"~","projectTerminals":[],"sessions":[
{"id":"draft-saved","cwd":"/Users/demo/code/minicode","harness":"claude","model":"claude:opus-5-5","modelSettings":{},"runtimeMode":"full-access","title":"New chat","worktreeCwd":"/Users/demo/code/minicode-worktrees/sidebar-polish"}
]}"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reminders {
    Answered,
    Held,
    Failed,
}

type Started<'a> = (
    Flow<'a>,
    FaultControl,
    crate::support::MockServer,
    tokio::runtime::Runtime,
);

fn started<'a>(
    cx: &'a mut TestAppContext,
    saved: Option<&str>,
    reminders: Reminders,
) -> Option<Started<'a>> {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return None;
    }
    let data = tempfile::tempdir().expect("a temporary data root");
    if let Some(saved) = saved {
        DeviceSettings::load(data.path())
            .set(snapshot::KEY, saved)
            .expect("the saved tabs are stored");
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("agents");
    let faults = FaultControl::open(runtime.handle(), &server);
    match reminders {
        Reminders::Answered => {}
        Reminders::Held => {
            faults.send(serde_json::json!({ "action": "hold", "method": "reminders.list" }));
        }
        Reminders::Failed => {
            faults.send(serde_json::json!({
                "action": "fail",
                "method": "reminders.list",
                "error": {
                    "code": "unavailable",
                    "message": "reminders cannot be read",
                    "uncertain": false,
                    "retryable": false
                }
            }));
        }
    }
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let mut flow = start_in(cx, runtime.handle().clone(), source, data);
    if reminders == Reminders::Held {
        flow.until(
            "the restore is read and the sessions listed while reminders wait",
            |workspace, _| {
                (matches!(workspace.restore, Restore::Saved | Restore::Session(_))
                    && !workspace.sessions.is_restorable()
                    && workspace.sessions.rows().any(|row| row.id == RUN)
                    && workspace.sessions.rows().any(|row| row.id == ORDINARY))
                .then_some(())
            },
        );
    }
    Some((flow, faults, server, runtime))
}

fn release_reminders(faults: &FaultControl) {
    faults.send(serde_json::json!({ "action": "release", "method": "reminders.list" }));
}

fn until_restored(flow: &mut Flow) {
    flow.until("the startup restore applies", |workspace, _| {
        (workspace.restore == Restore::Applied).then_some(())
    });
}

fn tabs(flow: &mut Flow) -> Vec<(String, String)> {
    flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .decks
            .tabs()
            .iter()
            .map(|tab| (tab.id.clone(), tab.content_id.clone()))
            .collect()
    })
}

fn tabs_showing(flow: &mut Flow, session: &str) -> usize {
    tabs(flow)
        .iter()
        .filter(|(_, content)| content == session)
        .count()
}

fn has_tab(flow: &mut Flow, id: &str) -> bool {
    tabs(flow).iter().any(|(tab, _)| tab == id)
}

fn active_session(flow: &mut Flow) -> Option<String> {
    flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace.decks.active_session().map(str::to_owned)
    })
}

fn until_shown(flow: &mut Flow, session: &'static str) -> Entity<crate::session_view::SessionView> {
    flow.until("the session shows", move |workspace, cx| {
        let view = workspace.open.as_ref()?;
        let id = view
            .read(cx)
            .live()
            .value()
            .map(|host| host.session.id.clone());
        (id.as_deref() == Some(session)).then(|| view.clone())
    })
}

fn open_row(flow: &mut Flow, session: &'static str) {
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        let row = workspace
            .sessions
            .rows()
            .find(|row| row.id == session)
            .cloned()
            .expect("the session is listed");
        workspace.open(&row, window, cx);
    });
}

#[gpui::test]
fn an_untouched_startup_restores_the_saved_tabs_and_their_active_tab(cx: &mut TestAppContext) {
    let Some((mut flow, _faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS), Reminders::Answered)
    else {
        return;
    };
    until_restored(&mut flow);
    until_shown(&mut flow, SAVED_ACTIVE);
    assert_eq!(
        tabs(&mut flow),
        [
            ("deck-rich".to_owned(), DOCUMENT.to_owned()),
            ("deck-parent".to_owned(), SAVED_ACTIVE.to_owned()),
        ]
    );
    assert_eq!(active_session(&mut flow).as_deref(), Some(SAVED_ACTIVE));
}

#[gpui::test]
fn a_run_opened_from_automations_before_the_startup_restore_stays_open_beside_the_saved_tabs(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS), Reminders::Held)
    else {
        return;
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.open_automations(None, window, cx)
    });
    release_reminders(&faults);
    flow.until(
        "the sessions load while Automations is open",
        |workspace, _| workspace.sessions.is_loaded().then_some(()),
    );
    flow.cx.run_until_parked();
    flow.workspace.read_with(flow.cx, |workspace, _| {
        assert!(workspace.automations_view().is_some());
        assert!(
            matches!(workspace.restore, Restore::Saved),
            "the restore waits while Automations is open"
        );
    });
    let action = crate::automations::AutomationAction::OpenRun {
        session_id: RUN.to_owned(),
        message_id: None,
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.automation_action(&action, window, cx)
    });
    until_restored(&mut flow);
    assert_eq!(active_session(&mut flow).as_deref(), Some(RUN));
    until_shown(&mut flow, RUN);
    assert_eq!(tabs_showing(&mut flow, RUN), 1);
    assert!(has_tab(&mut flow, "deck-rich"), "{:?}", tabs(&mut flow));
    assert!(has_tab(&mut flow, "deck-parent"), "{:?}", tabs(&mut flow));
}

#[gpui::test]
fn a_saved_session_opened_before_the_startup_restore_keeps_its_one_tab_view_and_unsaved_words(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS), Reminders::Held)
    else {
        return;
    };
    open_row(&mut flow, DOCUMENT);
    let view = until_shown(&mut flow, DOCUMENT);
    let composer = view.read_with(flow.cx, |view, _| view.composer().clone());
    composer.update(flow.cx, |composer, cx| {
        composer.append_insert("words not sent yet", cx)
    });
    release_reminders(&faults);
    until_restored(&mut flow);
    assert_eq!(active_session(&mut flow).as_deref(), Some(DOCUMENT));
    let same = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace.open.as_ref().map(Entity::entity_id) == Some(view.entity_id())
    });
    assert!(same, "the open session keeps its view");
    let typed = composer.read_with(flow.cx, |composer, cx| {
        composer
            .draft(cx)
            .map(|draft| draft.text.trim_end().to_owned())
    });
    assert_eq!(typed.as_deref(), Some("words not sent yet"));
    assert_eq!(
        tabs_showing(&mut flow, DOCUMENT),
        1,
        "{:?}",
        tabs(&mut flow)
    );
    assert!(has_tab(&mut flow, "deck-parent"), "{:?}", tabs(&mut flow));
}

#[gpui::test]
fn without_saved_tabs_a_session_opened_before_the_restore_stays_selected_beside_the_last_one(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, faults, _server, _runtime)) = started(cx, None, Reminders::Held) else {
        return;
    };
    open_row(&mut flow, ORDINARY);
    until_shown(&mut flow, ORDINARY);
    release_reminders(&faults);
    until_restored(&mut flow);
    assert_eq!(active_session(&mut flow).as_deref(), Some(ORDINARY));
    assert_eq!(tabs_showing(&mut flow, ORDINARY), 1);
    assert_eq!(
        tabs_showing(&mut flow, DOCUMENT),
        1,
        "{:?}",
        tabs(&mut flow)
    );
}

#[gpui::test]
fn a_run_opened_while_reminders_cannot_be_read_is_saved_beside_the_saved_tabs(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS), Reminders::Failed)
    else {
        return;
    };
    flow.until("the sessions are listed", |workspace, _| {
        workspace
            .sessions
            .rows()
            .any(|row| row.id == RUN)
            .then_some(())
    });
    let action = crate::automations::AutomationAction::OpenRun {
        session_id: RUN.to_owned(),
        message_id: None,
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.automation_action(&action, window, cx)
    });
    until_shown(&mut flow, RUN);
    flow.workspace.read_with(flow.cx, |workspace, _| {
        assert_eq!(
            workspace.restore,
            Restore::Saved,
            "without reminders the restore never applies"
        );
    });
    let saved = DeviceSettings::load(flow.data.path())
        .get(snapshot::KEY)
        .and_then(snapshot::parse)
        .expect("the layout is saved");
    let shown = saved
        .tabs
        .iter()
        .map(|tab| (tab.id.as_str(), tab.content_id.as_str()))
        .collect::<Vec<_>>();
    assert!(shown.contains(&("deck-rich", DOCUMENT)), "{shown:?}");
    assert!(shown.contains(&("deck-parent", ORDINARY)), "{shown:?}");
    let active = saved
        .tabs
        .iter()
        .find(|tab| tab.id == saved.active_tab_id)
        .map(|tab| tab.content_id.as_str());
    assert_eq!(active, Some(RUN), "{shown:?}");
}

#[gpui::test]
fn retrying_failed_reminders_applies_the_restore_and_keeps_the_run_opened_meanwhile(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS), Reminders::Failed)
    else {
        return;
    };
    flow.until("the sessions are listed", |workspace, _| {
        workspace
            .sessions
            .rows()
            .any(|row| row.id == RUN)
            .then_some(())
    });
    let action = crate::automations::AutomationAction::OpenRun {
        session_id: RUN.to_owned(),
        message_id: None,
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.automation_action(&action, window, cx)
    });
    until_shown(&mut flow, RUN);
    click(&mut flow, "retry-reminders");
    until_restored(&mut flow);
    assert_eq!(active_session(&mut flow).as_deref(), Some(RUN));
    assert_eq!(tabs_showing(&mut flow, RUN), 1);
    assert!(has_tab(&mut flow, "deck-rich"), "{:?}", tabs(&mut flow));
    assert!(has_tab(&mut flow, "deck-parent"), "{:?}", tabs(&mut flow));
}

fn saved_new_chat() -> minicode_app_client::rules::workspace_tabs::WorkspaceSessionStub {
    snapshot::parse(SAVED_TABS_WITH_A_NEW_CHAT)
        .and_then(|saved| {
            saved
                .sessions
                .into_iter()
                .find(|stub| stub.id == SAVED_DRAFT)
        })
        .expect("the saved new chat parses")
}

fn stored_new_chat(
    flow: &Flow,
) -> Option<minicode_app_client::rules::workspace_tabs::WorkspaceSessionStub> {
    DeviceSettings::load(flow.data.path())
        .get(snapshot::KEY)
        .and_then(snapshot::parse)
        .expect("the layout is saved")
        .sessions
        .into_iter()
        .find(|stub| stub.id == SAVED_DRAFT)
}

fn restored_new_chat(
    flow: &mut Flow,
) -> Option<minicode_app_client::rules::workspace_tabs::WorkspaceSessionStub> {
    flow.workspace.read_with(flow.cx, |workspace, cx| {
        workspace
            .new_sessions
            .get(SAVED_DRAFT)
            .and_then(|(draft, _)| draft.read(cx).snapshot(SAVED_DRAFT))
    })
}

fn open_run_early(flow: &mut Flow) {
    let action = crate::automations::AutomationAction::OpenRun {
        session_id: RUN.to_owned(),
        message_id: None,
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.automation_action(&action, window, cx)
    });
    until_shown(flow, RUN);
}

#[gpui::test]
fn a_saved_new_chat_keeps_its_tab_and_choices_when_a_run_opens_before_the_startup_restore(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS_WITH_A_NEW_CHAT), Reminders::Held)
    else {
        return;
    };
    open_run_early(&mut flow);
    assert_eq!(
        stored_new_chat(&flow),
        Some(saved_new_chat()),
        "the layout saved before the restore keeps the new chat"
    );
    release_reminders(&faults);
    until_restored(&mut flow);
    assert_eq!(active_session(&mut flow).as_deref(), Some(RUN));
    assert!(has_tab(&mut flow, SAVED_DRAFT_TAB), "{:?}", tabs(&mut flow));
    assert_eq!(restored_new_chat(&mut flow), Some(saved_new_chat()));
}

#[gpui::test]
fn a_saved_new_chat_survives_a_layout_save_while_reminders_cannot_be_read_and_returns_on_retry(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS_WITH_A_NEW_CHAT), Reminders::Failed)
    else {
        return;
    };
    flow.until("the sessions are listed", |workspace, _| {
        workspace
            .sessions
            .rows()
            .any(|row| row.id == RUN)
            .then_some(())
    });
    open_run_early(&mut flow);
    assert_eq!(stored_new_chat(&flow), Some(saved_new_chat()));
    click(&mut flow, "retry-reminders");
    until_restored(&mut flow);
    assert_eq!(active_session(&mut flow).as_deref(), Some(RUN));
    assert!(has_tab(&mut flow, SAVED_DRAFT_TAB), "{:?}", tabs(&mut flow));
    assert_eq!(restored_new_chat(&mut flow), Some(saved_new_chat()));
}

#[gpui::test]
fn a_saved_new_chat_closed_before_the_startup_restore_stays_closed(cx: &mut TestAppContext) {
    let Some((mut flow, faults, _server, _runtime)) =
        started(cx, Some(SAVED_TABS_WITH_A_NEW_CHAT), Reminders::Held)
    else {
        return;
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.close_tab(SAVED_DRAFT_TAB, window, cx)
    });
    open_run_early(&mut flow);
    assert_eq!(stored_new_chat(&flow), None);
    release_reminders(&faults);
    until_restored(&mut flow);
    assert!(
        !has_tab(&mut flow, SAVED_DRAFT_TAB),
        "{:?}",
        tabs(&mut flow)
    );
    assert_eq!(restored_new_chat(&mut flow), None);
    assert!(has_tab(&mut flow, "deck-parent"), "{:?}", tabs(&mut flow));
}
