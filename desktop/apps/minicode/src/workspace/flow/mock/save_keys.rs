use gpui::Focusable;
use minicode_connection::minicode_protocol::workspace::{FilesWriteText, WriteTextParams};

use minicode_ui::locator::Find;

use super::journeys::{demo_flow, press_found};
use super::*;
use crate::files::editor_pane::EditorPane;
use crate::files::saver::SaveStatus;
use crate::files::tree::TreeEvent;
use minicode_editor::element::Save;

pub(super) fn writes(flow: &Flow, path: &str) -> usize {
    let target = format!("\"path\":{}", serde_json::to_string(path).expect("json"));
    flow.sent
        .frames
        .lock()
        .expect("sent frames")
        .iter()
        .filter(|frame| frame.contains("files.writeText") && frame.contains(&target))
        .count()
}

fn type_at_end(flow: &mut Flow, pane: &Entity<EditorPane>, text: &str) {
    let editor = pane.read_with(flow.cx, |pane, _| pane.editor().cloned().expect("loaded"));
    editor.update(flow.cx, |editor, cx| {
        editor.update_model(cx, |model| {
            let end = model.len();
            model.edit(
                vec![(end..end, text.into())],
                minicode_editor::Selection::new(end, end),
                minicode_editor::EditKind::Input,
            )
        })
    });
    flow.cx.run_until_parked();
    assert!(pane.read_with(flow.cx, |pane, cx| pane.is_dirty(cx)));
}

fn command_s_saves_once(flow: &mut Flow, pane: &Entity<EditorPane>, path: &str) {
    let before = writes(flow, path);
    flow.cx.simulate_keystrokes("cmd-s");
    flow.until("⌘S saves the focused file", |_, cx| {
        (pane.read(cx).saver()?.read(cx).status() == &SaveStatus::Saved
            && !pane.read(cx).is_dirty(cx))
        .then_some(())
    });
    assert_eq!(writes(flow, path), before + 1, "one ⌘S writes once");
}

fn save_available(flow: &mut Flow) -> bool {
    flow.cx
        .update(|window, cx| window.is_action_available(&Save, cx))
}

#[gpui::test]
fn command_s_saves_the_focused_file_from_its_preview_and_its_find_bar_and_file_save_follows_focus(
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
    let path = format!("{root}/save_keys.md");
    flow.call::<FilesWriteText>(WriteTextParams {
        path: path.clone(),
        content: "# Notes\n".into(),
        expected: None,
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.tree_event(
            &TreeEvent::Open {
                path: path.clone(),
                pin: true,
            },
            window,
            cx,
        )
    });
    let pane = flow.until("the Markdown file opens", |workspace, cx| {
        let file = workspace.decks.active_file()?;
        let (pane, _) = workspace.editors.get(&file.id)?;
        pane.read(cx).editor()?;
        (pane.read(cx).path() == path).then(|| pane.clone())
    });

    type_at_end(&mut flow, &pane, "previewed\n");
    press_found(&mut flow, Find::Id("markdown-mode-preview".into()));
    let preview = pane.read_with(flow.cx, |pane, _| pane.preview().cloned().expect("preview"));
    assert!(
        flow.cx
            .update(|window, cx| preview.focus_handle(cx).contains_focused(window, cx)),
        "the Preview view holds focus"
    );
    assert!(
        save_available(&mut flow),
        "File ▸ Save is enabled in Preview"
    );
    command_s_saves_once(&mut flow, &pane, &path);

    press_found(&mut flow, Find::Id("markdown-mode-source".into()));
    type_at_end(&mut flow, &pane, "found\n");
    let editor = pane.read_with(flow.cx, |pane, _| pane.editor().cloned().expect("loaded"));
    editor.update_in(flow.cx, |editor, window, cx| {
        editor.open_search(false, window, cx)
    });
    flow.cx.run_until_parked();
    assert!(editor.read_with(flow.cx, |editor, _| editor.search_panel_open()));
    assert!(
        !flow
            .cx
            .update(|window, cx| editor.focus_handle(cx).is_focused(window)),
        "the find field, not the text, holds focus"
    );
    assert!(
        save_available(&mut flow),
        "File ▸ Save is enabled in the find bar"
    );
    command_s_saves_once(&mut flow, &pane, &path);

    editor.update_in(flow.cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    type_at_end(&mut flow, &pane, "typed\n");
    command_s_saves_once(&mut flow, &pane, &path);

    let workspace_focus = flow
        .workspace
        .read_with(flow.cx, |workspace, _| workspace.focus.clone());
    flow.cx
        .update(|window, cx| window.focus(&workspace_focus, cx));
    flow.cx.run_until_parked();
    assert!(
        !save_available(&mut flow),
        "File ▸ Save is disabled when no file holds focus"
    );
}

fn in_window_save(flow: &Flow) -> Option<bool> {
    use crate::workspace::menu_bar::{BarEntry, BarMenu, SAVE};
    flow.workspace.read_with(flow.cx, |workspace, cx| {
        workspace
            .bar_entries(BarMenu::File, cx)
            .into_iter()
            .find_map(|entry| match entry {
                BarEntry::Item {
                    command, disabled, ..
                } if command == SAVE => Some(!disabled),
                _ => None,
            })
    })
}

#[gpui::test]
fn the_in_window_file_menu_saves_the_focused_file_and_is_disabled_without_one(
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
    let path = format!("{root}/bar_save.rs");
    flow.call::<FilesWriteText>(WriteTextParams {
        path: path.clone(),
        content: "fn main() {}\n".into(),
        expected: None,
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.tree_event(
            &TreeEvent::Open {
                path: path.clone(),
                pin: true,
            },
            window,
            cx,
        )
    });
    let pane = flow.until("the file opens", |workspace, cx| {
        let file = workspace.decks.active_file()?;
        let (pane, _) = workspace.editors.get(&file.id)?;
        pane.read(cx).editor()?;
        (pane.read(cx).path() == path).then(|| pane.clone())
    });
    type_at_end(&mut flow, &pane, "// menu\n");
    assert_eq!(
        in_window_save(&flow),
        Some(true),
        "Save is listed and enabled"
    );

    let before = writes(&flow, &path);
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.run_bar_command(crate::workspace::menu_bar::SAVE, window, cx)
    });
    flow.until(
        "File ▸ Save in the window saves the focused file",
        |_, cx| {
            (pane.read(cx).saver()?.read(cx).status() == &SaveStatus::Saved
                && !pane.read(cx).is_dirty(cx))
            .then_some(())
        },
    );
    assert_eq!(writes(&flow, &path), before + 1, "one Save writes once");

    let session_tab = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .decks
            .session_tab(&session)
            .expect("the session's tab")
            .id
            .clone()
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.select_tab(&session_tab, window, cx)
    });
    flow.cx.run_until_parked();
    assert_eq!(
        in_window_save(&flow),
        Some(false),
        "Save is disabled when the active tab shows no file"
    );
}
