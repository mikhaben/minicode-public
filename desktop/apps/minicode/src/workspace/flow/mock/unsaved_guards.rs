use super::close_unsaved::{click_close, edit, has_edit, preview, tab_of, written};
use super::journeys::demo_flow;
use super::*;
use crate::files::saver::{AUTOSAVE_DELAY, SaveStatus};
use crate::workspace::session_menu::{DISCARD_NO, DISCARD_YES};

fn frames(flow: &Flow, needles: &[&str]) -> usize {
    flow.sent
        .frames
        .lock()
        .expect("sent frames")
        .iter()
        .filter(|frame| needles.iter().all(|needle| frame.contains(needle)))
        .count()
}

fn invoke(flow: &mut Flow, command: &str) {
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.invoke(
            &crate::shortcuts::Invoke {
                command: command.into(),
            },
            window,
            cx,
        )
    });
    flow.cx.run_until_parked();
}

fn strip(flow: &Flow) -> Vec<String> {
    flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .strip_tabs()
            .into_iter()
            .map(|tab| tab.id.clone())
            .collect()
    })
}

fn status(flow: &Flow, file_id: &str) -> SaveStatus {
    flow.workspace.read_with(flow.cx, |workspace, cx| {
        let (pane, _) = workspace.editors.get(file_id).expect("the file's editor");
        pane.read(cx)
            .saver()
            .expect("the file's saver")
            .read(cx)
            .status()
            .clone()
    })
}

fn path_frame(path: &str) -> String {
    format!("\"path\":{}", serde_json::to_string(path).expect("json"))
}

#[gpui::test]
fn closing_the_last_file_tab_leaves_an_empty_strip(cx: &mut TestAppContext) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let session = flow.first_idle();
    flow.open(&session);
    let path = written(&mut flow, "last_tab.rs");
    let file_id = preview(&mut flow, &path);
    let (session_tab, file_tab) = flow.workspace.read_with(flow.cx, |workspace, _| {
        (
            workspace
                .decks
                .session_tab(&session)
                .expect("the session's tab")
                .id
                .clone(),
            workspace
                .decks
                .active_id()
                .expect("the file's tab")
                .to_owned(),
        )
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.close_tab(&session_tab, window, cx)
    });
    flow.cx.run_until_parked();
    assert_eq!(strip(&flow), vec![file_tab], "only the file tab remains");

    invoke(&mut flow, "Tab: Close");
    assert!(
        strip(&flow).is_empty(),
        "Close Tab closes the last file tab to the empty workspace"
    );
    assert!(tab_of(&flow, &file_id).is_none());
}

#[gpui::test]
fn close_all_over_an_unsaved_file_asks_once_and_yes_leaves_an_empty_strip(cx: &mut TestAppContext) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let session = flow.first_idle();
    flow.open(&session);
    let path = written(&mut flow, "close_all.rs");
    let file_id = preview(&mut flow, &path);
    let editor = edit(&mut flow, &file_id);

    invoke(&mut flow, "Tab: Close All");
    assert!(
        flow.cx.has_pending_prompt(),
        "Close All over a dirty file asks"
    );
    flow.cx.simulate_prompt_answer(DISCARD_NO);
    flow.cx.run_until_parked();
    assert!(tab_of(&flow, &file_id).is_some(), "No keeps the file tab");
    assert!(has_edit(&flow, &editor), "No keeps the edit");

    invoke(&mut flow, "Tab: Close All");
    flow.cx.simulate_prompt_answer(DISCARD_YES);
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.has_pending_prompt(),
        "one question covers every tab"
    );
    assert!(
        strip(&flow).is_empty(),
        "Yes closes every tab, including a file tab processed last"
    );
}

#[gpui::test]
fn archiving_a_project_with_an_unsaved_file_tab_asks_and_no_keeps_the_project_and_the_edit(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let session = flow.first_idle();
    flow.open(&session);
    let root = flow.workspace.read_with(flow.cx, |workspace, cx| {
        workspace.tree_root(cx).expect("the session's project")
    });
    let path = written(&mut flow, "archive_project.rs");
    let file_id = preview(&mut flow, &path);
    let editor = edit(&mut flow, &file_id);
    let archive = |flow: &mut Flow| {
        flow.workspace.update_in(flow.cx, |workspace, window, cx| {
            workspace.archive_project(&root, window, cx)
        });
        flow.cx.run_until_parked();
    };

    archive(&mut flow);
    assert!(
        flow.cx.has_pending_prompt(),
        "archiving a project over an unsaved file tab asks first, as archiving a session does"
    );
    flow.cx.simulate_prompt_answer(DISCARD_NO);
    flow.cx.run_until_parked();
    assert_eq!(
        frames(&flow, &["\"projects.update\"", "\"archived\":true"]),
        0,
        "No archives nothing"
    );
    assert!(tab_of(&flow, &file_id).is_some(), "No keeps the file tab");
    assert!(has_edit(&flow, &editor), "No keeps the edit");

    archive(&mut flow);
    flow.cx.simulate_prompt_answer(DISCARD_YES);
    flow.until_sent_with("\"projects.update\"", &["\"archived\":true"]);
    flow.until("the archived project's file tab closes", |workspace, _| {
        (!workspace.decks.tabs().iter().any(|tab| {
            tab.editor_panes
                .iter()
                .any(|pane| pane.files.iter().any(|file| file.id == file_id))
        }))
        .then_some(())
    });
}

#[gpui::test]
fn a_typing_save_waits_while_a_discard_question_is_open_and_resumes_after_no(
    cx: &mut TestAppContext,
) {
    use crate::settings::remaining::data::Data;
    use minicode_app_client::rules::settings::EditorSave;
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let session = flow.first_idle();
    flow.open(&session);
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
    let path = written(&mut flow, "typing_close.rs");
    let file_id = preview(&mut flow, &path);
    let editor = edit(&mut flow, &file_id);
    let target = path_frame(&path);

    click_close(&mut flow, &file_id);
    assert!(flow.cx.has_pending_prompt());
    flow.cx.executor().advance_clock(AUTOSAVE_DELAY * 2);
    flow.cx.run_until_parked();
    assert_ne!(
        status(&flow, &file_id),
        SaveStatus::Saving,
        "the typing timer does not write while the question offers to discard the edit"
    );
    assert_eq!(
        frames(&flow, &["files.writeText", &target, "// unsaved"]),
        0
    );

    flow.cx.simulate_prompt_answer(DISCARD_NO);
    flow.cx.run_until_parked();
    assert!(has_edit(&flow, &editor), "No keeps the edit");
    flow.cx.executor().advance_clock(AUTOSAVE_DELAY);
    flow.until_sent_with("\"method\":\"files.writeText\"", &[&target, "// unsaved"]);
    flow.until("the edit is saved after No", |workspace, cx| {
        let (pane, _) = workspace.editors.get(&file_id)?;
        (pane.read(cx).saver()?.read(cx).status() == &SaveStatus::Saved).then_some(())
    });

    edit(&mut flow, &file_id);
    click_close(&mut flow, &file_id);
    flow.cx.executor().advance_clock(AUTOSAVE_DELAY * 2);
    flow.cx.run_until_parked();
    assert_ne!(status(&flow, &file_id), SaveStatus::Saving);
    flow.cx.simulate_prompt_answer(DISCARD_YES);
    flow.cx.run_until_parked();
    assert!(tab_of(&flow, &file_id).is_none(), "Yes closes the tab");
    assert_eq!(
        frames(&flow, &["files.writeText", &target, "// unsaved"]),
        1,
        "the discarded second edit is never written"
    );
}

#[gpui::test]
fn deleting_a_folder_names_how_many_open_files_have_unsaved_edits(cx: &mut TestAppContext) {
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let session = flow.first_idle();
    flow.open(&session);
    let first = written(&mut flow, "delete_guard_a.rs");
    let second = written(&mut flow, "delete_guard_b.rs");
    let first_id = preview(&mut flow, &first);
    edit(&mut flow, &first_id);
    let second_id = preview(&mut flow, &second);
    edit(&mut flow, &second_id);
    let folder = first
        .rsplit_once('/')
        .map(|(folder, _)| folder.to_owned())
        .expect("the file's folder");
    let tree = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace.tree.as_ref().expect("the Explorer").view.clone()
    });
    tree.update_in(flow.cx, |tree, window, cx| {
        tree.delete(folder.clone(), window, cx)
    });
    flow.cx.run_until_parked();
    let (question, detail) = flow.cx.pending_prompt().expect("deleting asks first");
    assert!(question.starts_with("Delete folder"), "{question}");
    assert_eq!(
        detail, "2 open files have unsaved edits that will be lost.",
        "the question names the unsaved edits it would discard"
    );
    flow.cx.simulate_prompt_answer("Cancel");
    flow.cx.run_until_parked();
    assert!(tab_of(&flow, &first_id).is_some() && tab_of(&flow, &second_id).is_some());
    assert_eq!(
        frames(&flow, &["files.delete"]),
        0,
        "Cancel deletes nothing"
    );
}
