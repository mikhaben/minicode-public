use minicode_app_client::rules::settings::EditorSave;

use super::archive_unsaved::edited_beside_session;
use super::*;
use crate::files::saver::AUTOSAVE_DELAY;
use crate::settings::remaining::data::Data;
use crate::support::mock_fault::{FaultControl, wire_error};
use crate::workspace::session_menu::DISCARD_YES;

const SESSION: &str = "session-2";

fn saves_after_typing(flow: &mut Flow, editor: &Entity<minicode_editor::Editor>) {
    let machine = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace.machine.clone().expect("the mock machine")
    });
    let shared = flow.cx.update(|_, cx| Data::shared(machine, cx));
    flow.until("the machine's editor settings load", |_, cx| {
        shared.read(cx).app_loaded.then_some(())
    });
    shared.update(flow.cx, |data, cx| {
        for change in EditorSave::AfterTyping.changes() {
            data.set_app(change, cx);
        }
    });
    flow.until("After typing stops is saved", |_, cx| {
        let data = shared.read(cx);
        (data.pending.is_empty() && data.values().app.editor_save() == EditorSave::AfterTyping)
            .then_some(())
    });
    editor.update(flow.cx, |editor, cx| {
        editor.update_model(cx, |model| {
            let end = model.len();
            model.edit(
                vec![(end..end, "// typed\n".into())],
                minicode_editor::Selection::new(end, end),
                minicode_editor::EditKind::Input,
            )
        })
    });
    flow.cx.run_until_parked();
}

fn discarded_writes(flow: &Flow) -> usize {
    flow.sent
        .frames
        .lock()
        .expect("sent frames")
        .iter()
        .filter(|frame| frame.contains("files.writeText") && frame.contains("// unsaved"))
        .count()
}

fn typing_timer_passes(flow: &mut Flow) {
    flow.cx.executor().advance_clock(AUTOSAVE_DELAY * 3);
    flow.cx.run_until_parked();
}

fn session_open(flow: &Flow) -> bool {
    flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .decks
            .tabs()
            .iter()
            .any(|tab| tab.content_id == SESSION)
    })
}

fn archive(flow: &mut Flow) {
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.archive_sessions(vec![SESSION.to_owned()], true, window, cx)
    });
    flow.until_asked();
    flow.cx.simulate_prompt_answer(DISCARD_YES);
    flow.until_sent_with("\"method\":\"sessions.update\"", &["\"archived\":true"]);
}

#[gpui::test]
fn a_confirmed_archive_never_writes_the_discarded_edit_while_its_request_is_pending(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, editor, (server, runtime))) = edited_beside_session(cx) else {
        return;
    };
    let faults = FaultControl::open(runtime.handle(), &server);
    saves_after_typing(&mut flow, &editor);
    faults.send(serde_json::json!({ "action": "hold", "method": "sessions.update" }));

    archive(&mut flow);
    typing_timer_passes(&mut flow);
    assert!(session_open(&flow), "the archive request is still pending");
    assert_eq!(
        discarded_writes(&flow),
        0,
        "the typing timer must not write an edit the user agreed to discard"
    );

    faults.send(serde_json::json!({ "action": "release", "method": "sessions.update" }));
    flow.until("the archived session's tab closes", |workspace, _| {
        (!workspace
            .decks
            .tabs()
            .iter()
            .any(|tab| tab.content_id == SESSION))
        .then_some(())
    });
    typing_timer_passes(&mut flow);
    assert_eq!(
        discarded_writes(&flow),
        0,
        "the discarded edit is never written"
    );
}

#[gpui::test]
fn a_failed_archive_keeps_the_tab_and_resumes_typing_saves(cx: &mut TestAppContext) {
    let Some((mut flow, editor, (server, runtime))) = edited_beside_session(cx) else {
        return;
    };
    let faults = FaultControl::open(runtime.handle(), &server);
    saves_after_typing(&mut flow, &editor);
    faults.send(serde_json::json!({
        "action": "fail",
        "method": "sessions.update",
        "times": 1,
        "error": wire_error("unavailable", "Synthetic archive refusal")
    }));

    archive(&mut flow);
    flow.until_asked();
    flow.cx.simulate_prompt_answer("OK");
    flow.cx.run_until_parked();
    assert!(
        session_open(&flow),
        "a failed archive keeps the session's tab"
    );
    assert_eq!(discarded_writes(&flow), 0);

    typing_timer_passes(&mut flow);
    flow.until_sent_with(
        "\"method\":\"files.writeText\"",
        &["// unsaved", "// typed"],
    );
}

#[gpui::test]
fn a_confirmed_delete_never_writes_the_discarded_edit_while_its_request_is_pending(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, editor, (server, runtime))) = edited_beside_session(cx) else {
        return;
    };
    let faults = FaultControl::open(runtime.handle(), &server);
    saves_after_typing(&mut flow, &editor);
    faults.send(serde_json::json!({ "action": "hold", "method": "sessions.delete" }));

    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.delete_sessions(vec![SESSION.to_owned()], window, cx)
    });
    flow.until_asked();
    flow.cx.simulate_prompt_answer(DISCARD_YES);
    flow.until_sent_with("\"method\":\"sessions.delete\"", &[]);
    typing_timer_passes(&mut flow);
    assert!(session_open(&flow), "the delete request is still pending");
    assert_eq!(
        discarded_writes(&flow),
        0,
        "the typing timer must not write an edit the user agreed to discard"
    );

    faults.send(serde_json::json!({ "action": "release", "method": "sessions.delete" }));
    flow.until("the deleted session's tab closes", |workspace, _| {
        (!workspace
            .decks
            .tabs()
            .iter()
            .any(|tab| tab.content_id == SESSION))
        .then_some(())
    });
    typing_timer_passes(&mut flow);
    assert_eq!(
        discarded_writes(&flow),
        0,
        "the discarded edit is never written"
    );
}

fn guarded_window(flow: &mut Flow) {
    let workspace = flow.workspace.clone();
    let root = flow.data.path().to_owned();
    flow.cx.update(|window, cx| {
        crate::window::install(
            |_, _| Ok(()),
            move |cx| crate::app::workspace_for(None, &root, false, cx),
            cx,
        );
        crate::window::watch(&workspace, crate::window::state::MAIN, window, cx);
    });
}

fn question(flow: &Flow) -> Option<String> {
    flow.cx.cx.pending_prompt().map(|(question, _)| question)
}

#[gpui::test]
fn cancelling_a_close_question_does_not_resume_saves_a_pending_archive_holds(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, editor, (server, runtime))) = edited_beside_session(cx) else {
        return;
    };
    let faults = FaultControl::open(runtime.handle(), &server);
    saves_after_typing(&mut flow, &editor);
    guarded_window(&mut flow);
    faults.send(serde_json::json!({ "action": "hold", "method": "sessions.update" }));
    archive(&mut flow);

    assert!(
        !flow.cx.simulate_close(),
        "closing the window over the unsaved file asks"
    );
    flow.cx.run_until_parked();
    assert_eq!(
        question(&flow).as_deref(),
        Some(crate::window::CLOSE_QUESTION)
    );
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    typing_timer_passes(&mut flow);
    assert!(session_open(&flow), "the archive request is still pending");
    assert_eq!(
        discarded_writes(&flow),
        0,
        "Cancel on the close question must not resume saves the pending archive still holds"
    );

    faults.send(serde_json::json!({ "action": "release", "method": "sessions.update" }));
    flow.until("the archived session's tab closes", |workspace, _| {
        (!workspace
            .decks
            .tabs()
            .iter()
            .any(|tab| tab.content_id == SESSION))
        .then_some(())
    });
    typing_timer_passes(&mut flow);
    assert_eq!(
        discarded_writes(&flow),
        0,
        "the discarded edit is never written"
    );
}

#[gpui::test]
fn an_archive_that_ends_first_does_not_resume_saves_an_open_quit_question_holds(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, editor, (server, runtime))) = edited_beside_session(cx) else {
        return;
    };
    let faults = FaultControl::open(runtime.handle(), &server);
    saves_after_typing(&mut flow, &editor);
    guarded_window(&mut flow);
    faults.send(serde_json::json!({
        "action": "fail",
        "method": "sessions.update",
        "times": 1,
        "error": wire_error("unavailable", "Synthetic archive refusal")
    }));
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.archive_sessions(vec![SESSION.to_owned()], true, window, cx)
    });
    flow.until_asked();
    assert!(
        !flow.cx.cx.simulate_terminate_request(),
        "the Dock's Quit asks over the unsaved file"
    );
    flow.cx.run_until_parked();

    flow.cx.simulate_prompt_answer(DISCARD_YES);
    flow.until_sent_with("\"method\":\"sessions.update\"", &["\"archived\":true"]);
    typing_timer_passes(&mut flow);
    assert!(session_open(&flow), "the refused archive keeps the session");
    assert_eq!(
        question(&flow).as_deref(),
        Some(crate::window::QUIT_QUESTION),
        "the quit question is still open behind the archive's ending"
    );
    assert_eq!(
        discarded_writes(&flow),
        0,
        "the archive ending must not resume saves the open quit question still holds"
    );

    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.until_asked();
    flow.cx.simulate_prompt_answer("OK");
    typing_timer_passes(&mut flow);
    flow.until_sent_with(
        "\"method\":\"files.writeText\"",
        &["// unsaved", "// typed"],
    );
}
