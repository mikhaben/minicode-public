use super::journeys::{click, demo_flow, until_drawn};
use super::journeys_deck::frames;
use super::*;

const RUNNING_RUN: &str = "auto-run-deploy";
const FINISHED_RUN: &str = "auto-run-triage";

fn drawn(flow: &mut Flow, selector: &'static str) -> bool {
    flow.cx.update(|window, _| window.refresh());
    flow.cx.run_until_parked();
    flow.cx.debug_bounds(selector).is_some()
}

fn opened(flow: &mut Flow, session: &str, ready: &'static str) {
    flow.open(session);
    until_drawn(flow, ready);
}

#[gpui::test]
fn a_run_session_docks_its_runtime_with_stop_while_it_works_and_no_composer(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "agents") else {
        return;
    };
    opened(&mut flow, RUNNING_RUN, "subagent-stop");
    assert!(
        !drawn(&mut flow, "composer"),
        "a run session has no composer"
    );
    assert!(
        !drawn(&mut flow, "subagent-finished"),
        "a working run is not finished"
    );
    let from = frames(&flow.sent).len();
    click(&mut flow, "subagent-stop");
    let sent = flow.sent.clone();
    flow.until("Stop cancels the run in its own session", |_, _| {
        frames(&sent)
            .into_iter()
            .skip(from)
            .any(|frame| {
                frame["t"] == "req"
                    && frame["method"] == "sessions.cancel"
                    && frame["params"]["sessionId"] == RUNNING_RUN
                    && frame["params"]["runId"] == "auto-run-deploy-1"
            })
            .then_some(())
    });

    opened(&mut flow, FINISHED_RUN, "subagent-finished");
    assert!(
        !drawn(&mut flow, "composer"),
        "a finished run session still has no composer"
    );
    assert!(
        !drawn(&mut flow, "subagent-stop"),
        "a finished run offers no Stop"
    );
}

#[gpui::test]
fn an_ordinary_session_and_an_ordinary_attached_session_keep_their_composer(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "agents") else {
        return;
    };
    for session in ["agent-parent", "agent-test-writer"] {
        opened(&mut flow, session, "composer");
        assert!(
            !drawn(&mut flow, "subagent-dock"),
            "{session} is not a run session, so it has no runtime dock"
        );
    }
}

fn open_run(flow: &mut Flow, message: &str) -> Entity<crate::session_view::SessionView> {
    flow.until("the workspace restores its saved tabs", |workspace, _| {
        (workspace.sessions.is_loaded() && workspace.restore == crate::workspace::Restore::Applied)
            .then_some(())
    });
    let action = crate::automations::AutomationAction::OpenRun {
        session_id: "auto-release".to_owned(),
        message_id: Some(message.to_owned()),
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.automation_action(&action, window, cx)
    });
    let view = flow.until("the target opens with its turns", |workspace, cx| {
        let view = workspace.open.as_ref()?;
        let session = view.read(cx);
        let id = session.live().value().map(|host| host.session.id.as_str());
        (id == Some("auto-release") && !session.transcript().turns().is_empty())
            .then(|| view.clone())
    });
    flow.cx.update(|window, _| window.refresh());
    flow.cx.run_until_parked();
    view
}

#[gpui::test]
fn c10_a_direct_runs_row_opens_its_target_at_the_automations_message(cx: &mut TestAppContext) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "agents") else {
        return;
    };
    let view = open_run(&mut flow, "auto-release-direct");
    let pending = view.read_with(flow.cx, |view, _| {
        view.transcript().pending_reveal().map(str::to_owned)
    });
    assert_eq!(pending, None);
    assert!(super::conversation::revealed_in_view(
        &mut flow,
        &view,
        "auto-release-direct"
    ));
    assert!(!view.read_with(flow.cx, |view, _| view.transcript().feed().is_following()));
}

#[gpui::test]
fn c13_a_direct_runs_row_opens_its_target_at_its_end_when_the_message_is_gone(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "agents") else {
        return;
    };
    let view = open_run(&mut flow, "auto-release-gone");
    assert!(
        view.read_with(flow.cx, |view, _| view.transcript().feed().is_following()),
        "the target follows its end"
    );
}
