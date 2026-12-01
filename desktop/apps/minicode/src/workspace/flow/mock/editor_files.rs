use minicode_connection::minicode_protocol::workspace::{
    FilesRename, FilesWriteText, RenameParams, WriteTextParams,
};

use super::*;
use crate::files::tree::TreeEvent;
use gpui::Focusable;
use minicode_app_client::rules::workspace_tabs::files_in_workspace_tabs;

struct Served {
    _server: crate::support::MockServer,
    _runtime: tokio::runtime::Runtime,
}

fn project(cx: &mut TestAppContext) -> Option<(Flow<'_>, String, Served)> {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return None;
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("demo");
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let mut flow = start(cx, runtime.handle().clone(), source);
    let session = flow.first_idle();
    flow.open(&session);
    let root = flow.workspace.read_with(flow.cx, |workspace, cx| {
        workspace.tree_root(cx).expect("the session's project")
    });
    Some((
        flow,
        root,
        Served {
            _server: server,
            _runtime: runtime,
        },
    ))
}

fn write(flow: &mut Flow, path: &str, content: &str) {
    flow.call::<FilesWriteText>(WriteTextParams {
        path: path.to_owned(),
        content: content.to_owned(),
        expected: None,
    });
}

fn click_file(flow: &mut Flow, path: &str) -> Entity<crate::files::editor_pane::EditorPane> {
    let path = path.to_owned();
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.tree_event(
            &TreeEvent::Open {
                path: path.clone(),
                pin: false,
            },
            window,
            cx,
        )
    });
    flow.until("the clicked file opens in an editor", |workspace, cx| {
        let file = workspace.decks.active_file()?;
        let (pane, _) = workspace.editors.get(&file.id)?;
        pane.read(cx).editor()?;
        (pane.read(cx).path() == path).then(|| pane.clone())
    })
}

fn type_at_end(flow: &mut Flow, pane: &Entity<crate::files::editor_pane::EditorPane>, text: &str) {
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
}

fn editor_text(flow: &mut Flow, pane: &Entity<crate::files::editor_pane::EditorPane>) -> String {
    pane.read_with(flow.cx, |pane, cx| {
        pane.editor().expect("loaded").read(cx).model().text()
    })
}

#[gpui::test]
fn an_edited_preview_stays_open_when_another_file_is_clicked(cx: &mut TestAppContext) {
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    let (first, second) = (format!("{root}/notes-a.txt"), format!("{root}/notes-b.txt"));
    write(&mut flow, &first, "first\n");
    write(&mut flow, &second, "second\n");

    let edited = click_file(&mut flow, &first);
    type_at_end(&mut flow, &edited, "unsaved\n");
    click_file(&mut flow, &second);

    let kept = flow.workspace.read_with(flow.cx, |workspace, _| {
        files_in_workspace_tabs(workspace.decks.tabs())
            .into_iter()
            .filter(|file| file.path == first)
            .map(|file| (file.preview, workspace.editors.contains_key(&file.id)))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        kept,
        vec![(false, true)],
        "an edit pins the preview, as React's onFileDirtyChange does, so the next click opens beside it"
    );
    assert_eq!(editor_text(&mut flow, &edited), "first\nunsaved\n");
}

#[gpui::test]
fn renaming_an_open_file_moves_its_editor_and_saves_to_the_new_path(cx: &mut TestAppContext) {
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    let (from, to) = (format!("{root}/draft.txt"), format!("{root}/draft.rs"));
    write(&mut flow, &from, "draft\n");
    let pane = click_file(&mut flow, &from);
    type_at_end(&mut flow, &pane, "kept\n");

    flow.call::<FilesRename>(RenameParams {
        path: from.clone(),
        name: "draft.rs".into(),
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.tree_event(
            &TreeEvent::Moved {
                from: from.clone(),
                to: to.clone(),
            },
            window,
            cx,
        )
    });
    flow.cx.run_until_parked();

    let (path, saver, language, same) = flow.workspace.read_with(flow.cx, |workspace, cx| {
        let file = workspace
            .decks
            .active_file()
            .expect("the renamed tab stays");
        let (open, _) = workspace.editors.get(&file.id).expect("its editor stays");
        let open = open.read(cx);
        (
            open.path().to_owned(),
            open.saver().expect("loaded").read(cx).path().to_owned(),
            open.editor().expect("loaded").read(cx).language(),
            workspace
                .editors
                .get(&file.id)
                .is_some_and(|(open, _)| open == &pane),
        )
    });
    assert!(same, "the live editor survives the rename");
    assert_eq!((path.as_str(), saver.as_str()), (to.as_str(), to.as_str()));
    assert_eq!(language, minicode_syntax::editor::language_for_path(&to));
    assert_eq!(editor_text(&mut flow, &pane), "draft\nkept\n");

    let saver = pane.read_with(flow.cx, |pane, _| pane.saver().cloned().expect("loaded"));
    saver.update(flow.cx, |saver, cx| saver.save(false, cx));
    let target = format!("\"path\":{}", serde_json::to_string(&to).expect("json"));
    flow.until_sent_with("\"method\":\"files.writeText\"", &[&target, "kept"]);
    flow.until("the save lands at the new path", |_, cx| {
        (saver.read(cx).status() == &crate::files::saver::SaveStatus::Saved).then_some(())
    });
}

#[gpui::test]
fn the_changes_panel_marks_the_diff_open_in_the_active_tab(cx: &mut TestAppContext) {
    use crate::rail::Sidebar;
    use crate::source_control::changes::ChangesEvent;
    use minicode_app_client::rules::git_rules::working_tree::DiffSide;
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.show_sidebar(Sidebar::Changes, window, cx)
    });
    let panel = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .changes
            .as_ref()
            .expect("the Changes tab")
            .view
            .clone()
    });
    let (path, relative) = flow.until("the panel lists an unstaged file", |_, cx| {
        let file = panel
            .read(cx)
            .index()?
            .files
            .iter()
            .find(|file| file.unstaged)?
            .clone();
        Some((file.path, file.relative))
    });
    assert_eq!(
        panel.read_with(flow.cx, |panel, _| panel.selected().cloned()),
        None
    );

    panel.update(flow.cx, |_, cx| {
        cx.emit(ChangesEvent::OpenFile {
            path,
            side: DiffSide::Unstaged,
            pin: false,
        })
    });
    flow.cx.run_until_parked();
    assert_eq!(
        panel.read_with(flow.cx, |panel, _| panel.selected().cloned()),
        Some((relative, Some(DiffSide::Unstaged))),
        "React passes the active review tab's path and side as selectedPath/selectedKind"
    );

    let plain = format!("{root}/plain.txt");
    write(&mut flow, &plain, "plain\n");
    click_file(&mut flow, &plain);
    assert_eq!(
        panel.read_with(flow.cx, |panel, _| panel.selected().cloned()),
        None,
        "opening a plain file clears the mark"
    );
}

#[gpui::test]
fn quick_open_reuses_one_preview_tab_like_react_does(cx: &mut TestAppContext) {
    use crate::palette::{PalettePicked, PaletteView, Picked};
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    let pick = |flow: &mut Flow, relative: &str| {
        flow.workspace.update_in(flow.cx, |workspace, window, cx| {
            workspace.open_palette(crate::palette::Mode::Files, window, cx)
        });
        let palette = flow.workspace.read_with(flow.cx, |workspace, cx| {
            workspace
                .overlays
                .read(cx)
                .top()
                .and_then(|layer| layer.clone().downcast::<PaletteView>().ok())
                .expect("Go to File opens")
        });
        palette.update(flow.cx, |_, cx| {
            cx.emit(PalettePicked::Picked(Picked::File {
                path: relative.into(),
                line: None,
                column: None,
            }))
        });
        flow.cx.run_until_parked();
    };
    let files = |flow: &mut Flow| {
        flow.workspace.read_with(flow.cx, |workspace, _| {
            files_in_workspace_tabs(workspace.decks.tabs())
                .into_iter()
                .map(|file| (file.path.clone(), file.preview))
                .collect::<Vec<_>>()
        })
    };
    write(&mut flow, &format!("{root}/pick-a.txt"), "a\n");
    write(&mut flow, &format!("{root}/pick-b.txt"), "b\n");
    pick(&mut flow, &format!("{root}/pick-a.txt"));
    pick(&mut flow, &format!("{root}/pick-b.txt"));
    assert_eq!(
        files(&mut flow),
        vec![(format!("{root}/pick-b.txt"), true)],
        "a picked file opens as the preview, so the next pick replaces it"
    );
}

#[gpui::test]
fn a_file_opened_from_the_explorer_takes_keyboard_focus_once_it_loads(cx: &mut TestAppContext) {
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    let path = format!("{root}/focus.txt");
    write(&mut flow, &path, "focus\n");
    let pane = click_file(&mut flow, &path);
    let editor = pane.read_with(flow.cx, |pane, _| pane.editor().cloned().expect("loaded"));
    let focused = flow.workspace.update_in(flow.cx, |_, window, cx| {
        editor.focus_handle(cx).is_focused(window)
    });
    assert!(
        focused,
        "React's FileEditor focuses its view when it mounts in the active tab"
    );
    flow.cx.dispatch_action(crate::shortcuts::Invoke {
        command: crate::files::editor_pane::FIND.into(),
    });
    assert!(
        editor.read_with(flow.cx, |editor, _| editor.search_panel_open()),
        "so Edit ▸ Find reaches it straight after opening"
    );
}

#[gpui::test]
fn the_changes_view_choice_is_saved_on_the_device_and_restored_on_the_next_launch(
    cx: &mut TestAppContext,
) {
    use crate::rail::Sidebar;
    use crate::source_control::actions::{CHANGES_VIEW_SETTING, ChangesView};
    use crate::source_control::changes::ChangesMemory;
    let Some((mut flow, _root, _served)) = project(cx) else {
        return;
    };
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.show_sidebar(Sidebar::Changes, window, cx)
    });
    let panel = |flow: &mut Flow| {
        flow.workspace.read_with(flow.cx, |workspace, _| {
            workspace
                .changes
                .as_ref()
                .expect("the Changes tab")
                .view
                .clone()
        })
    };
    let first = panel(&mut flow);
    first.update(flow.cx, |panel, cx| panel.toggle_view(cx));
    flow.cx.run_until_parked();
    assert_eq!(
        flow.workspace.read_with(flow.cx, |workspace, _| {
            workspace
                .settings
                .get(CHANGES_VIEW_SETTING)
                .map(str::to_owned)
        }),
        Some("tree".to_owned()),
        "React's saveChangesView writes monocode.changesView"
    );

    flow.cx.update(|_, cx| cx.remove_global::<ChangesMemory>());
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.changes = None;
        workspace.ensure_changes(window, cx);
    });
    let restored = panel(&mut flow);
    assert_eq!(
        restored.read_with(flow.cx, |panel, _| panel.view()),
        ChangesView::Tree,
        "a fresh launch reads the saved view, as React's loadChangesView does"
    );
}

#[gpui::test]
fn the_clock_preference_reaches_the_open_history_card(cx: &mut TestAppContext) {
    use crate::rail::Sidebar;
    use crate::settings::appearance::Preferences;
    use minicode_ui::a11y::Tree;
    let Some((mut flow, _root, _served)) = project(cx) else {
        return;
    };
    let prefer = |flow: &mut Flow, clock: &str| {
        flow.cx.update(|_, cx| {
            cx.set_global(Preferences {
                clock: clock.into(),
                ..Preferences::default()
            })
        });
        flow.cx.run_until_parked();
    };
    let committed = |flow: &mut Flow| {
        flow.cx.update(|window, _| window.refresh());
        flow.cx.run_until_parked();
        flow.cx.update(|window, _| {
            Tree::read(window)
                .expect("the accessibility tree")
                .controls()
                .into_iter()
                .find(|control| control.role == "Group" && control.name.starts_with("Committed "))
                .map(|control| control.name)
        })
    };
    prefer(&mut flow, "24h");
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.show_panel(Sidebar::History, window, cx)
    });
    flow.cx.simulate_a11y_activation();
    let graph = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .changes
            .as_ref()
            .expect("the History tab")
            .graph
            .clone()
    });
    flow.until("the history rows", |_, cx| {
        (!graph.read(cx).rows().is_empty()).then_some(())
    });
    flow.cx.update(|window, _| window.refresh());
    flow.cx.run_until_parked();
    let author = flow
        .cx
        .debug_bounds("history-author-0")
        .expect("the first commit's author button");
    flow.cx
        .simulate_click(author.center(), gpui::Modifiers::none());
    let before = committed(&mut flow).expect("the open card's Committed row");
    prefer(&mut flow, "12h");
    let after = committed(&mut flow).expect("the card stays open");
    assert_ne!(
        after, before,
        "the open card kept the 24-hour time after the 12-hour preference"
    );
}

#[gpui::test]
fn on_focus_loss_saves_a_dotenv_when_another_explorer_file_takes_focus_and_a_discarded_tab_writes_nothing(
    cx: &mut TestAppContext,
) {
    use crate::files::saver::SaveStatus;
    use minicode_app_client::rules::settings::EditorSave;
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    let (dotenv, notes) = (format!("{root}/.env"), format!("{root}/notes.txt"));
    write(&mut flow, &dotenv, "SYNTHETIC_FLAG=off\n");
    write(&mut flow, &notes, "notes\n");
    choose_save(&mut flow, EditorSave::OnFocusLoss);

    let edited = click_file(&mut flow, &dotenv);
    flow.cx.simulate_input("EXTRA=1\n");
    assert!(edited.read_with(flow.cx, |pane, cx| pane.is_dirty(cx)));
    let opened = click_file(&mut flow, &notes);
    let target = format!("\"path\":{}", serde_json::to_string(&dotenv).expect("json"));
    flow.until_sent_with("\"method\":\"files.writeText\"", &[&target, "EXTRA=1"]);
    flow.until("the .env save lands", |_, cx| {
        (edited.read(cx).saver()?.read(cx).status() == &SaveStatus::Saved).then_some(())
    });
    assert!(!edited.read_with(flow.cx, |pane, cx| pane.is_dirty(cx)));

    flow.cx.simulate_input("discarded\n");
    assert!(opened.read_with(flow.cx, |pane, cx| pane.is_dirty(cx)));
    let tab = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .decks
            .active_id()
            .expect("the file tab")
            .to_owned()
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.close_tab(&tab, window, cx)
    });
    flow.cx
        .simulate_prompt_answer(crate::workspace::session_menu::DISCARD_YES);
    flow.cx.run_until_parked();
    let discarded_writes = flow
        .sent
        .frames
        .lock()
        .expect("sent frames")
        .iter()
        .filter(|frame| frame.contains("files.writeText") && frame.contains("discarded"))
        .count();
    assert_eq!(
        discarded_writes, 0,
        "a tab closed with Discard is not saved by its own focus loss"
    );
    assert!(
        flow.workspace
            .read_with(flow.cx, |workspace, _| workspace.decks.tab(&tab).is_none())
    );
}

fn choose_save(flow: &mut Flow, save: minicode_app_client::rules::settings::EditorSave) {
    use crate::settings::remaining::data::Data;
    let machine = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace.machine.clone().expect("the mock machine")
    });
    let shared = flow.cx.update(|_, cx| Data::shared(machine, cx));
    flow.until("the machine's editor settings load", |_, cx| {
        shared.read(cx).app_loaded.then_some(())
    });
    shared.update(flow.cx, |data, cx| {
        for change in save.changes() {
            data.set_app(change, cx);
        }
    });
    flow.until("the chosen save is stored", |_, cx| {
        let data = shared.read(cx);
        (data.pending.is_empty() && data.values().app.editor_save() == save).then_some(())
    });
}

fn save_status(
    flow: &mut Flow,
    pane: &Entity<crate::files::editor_pane::EditorPane>,
) -> crate::files::saver::SaveStatus {
    pane.read_with(flow.cx, |pane, cx| {
        pane.saver().expect("saver").read(cx).status().clone()
    })
}

fn focused(flow: &mut Flow) -> Option<gpui::FocusHandle> {
    flow.cx.update(|window, cx| window.focused(cx))
}

fn invoke(flow: &mut Flow, command: &str) {
    flow.cx.dispatch_action(crate::shortcuts::Invoke {
        command: command.into(),
    });
    flow.cx.run_until_parked();
}

fn focus(flow: &mut Flow, handle: &gpui::FocusHandle) {
    flow.cx.update(|window, cx| window.focus(handle, cx));
    flow.cx.run_until_parked();
    assert_eq!(focused(flow).as_ref(), Some(handle));
}

fn activate(flow: &mut Flow) {
    flow.cx.update(|window, _| window.activate_window());
    flow.cx.run_until_parked();
}

fn focus_explorer(flow: &mut Flow) {
    let tree = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace.tree.as_ref().expect("the Explorer").view.clone()
    });
    flow.cx
        .update(|window, cx| window.focus(&tree.focus_handle(cx), cx));
    flow.cx.run_until_parked();
    assert!(
        flow.cx
            .update(|window, cx| tree.focus_handle(cx).contains_focused(window, cx)),
        "the drawn Explorer holds focus"
    );
}

#[gpui::test]
fn on_focus_loss_treats_the_find_and_replace_bars_as_the_file_and_saves_once_when_focus_leaves_them(
    cx: &mut TestAppContext,
) {
    use super::save_keys::writes;
    use crate::files::editor_pane::{FIND, REPLACE};
    use crate::files::saver::SaveStatus;
    use minicode_app_client::rules::settings::EditorSave;
    let Some((mut flow, root, served)) = project(cx) else {
        return;
    };
    activate(&mut flow);
    let dotenv = format!("{root}/.env");
    write(&mut flow, &dotenv, "SYNTHETIC_FLAG=off\n");
    let setup = writes(&flow, &dotenv);
    let saves = |flow: &Flow| writes(flow, &dotenv) - setup;
    choose_save(&mut flow, EditorSave::OnFocusLoss);
    let faults =
        crate::support::mock_fault::FaultControl::open(served._runtime.handle(), &served._server);
    let hold = serde_json::json!({ "action": "hold", "method": "files.writeText" });
    let release = serde_json::json!({ "action": "release", "method": "files.writeText" });
    let pane = click_file(&mut flow, &dotenv);
    let editor = pane.read_with(flow.cx, |pane, _| pane.editor().cloned().expect("loaded"));
    let editor_focus = editor.read_with(flow.cx, |editor, cx| editor.focus_handle(cx));
    let saved = |flow: &mut Flow, label: &str| {
        flow.until(label, |_, cx| {
            (pane.read(cx).saver()?.read(cx).status() == &SaveStatus::Saved).then_some(())
        })
    };

    faults.send(hold.clone());
    flow.cx.simulate_input("EXTRA=1\n");
    invoke(&mut flow, FIND);
    let find = focused(&mut flow).expect("the find field holds focus");
    assert!(find != editor_focus);
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Idle,
        "editor → find starts no save while writes are held"
    );
    invoke(&mut flow, REPLACE);
    let replace = focused(&mut flow).expect("the replace field holds focus");
    assert!(replace != find && replace != editor_focus);
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Idle,
        "find → replace starts no save"
    );
    focus(&mut flow, &editor_focus);
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Idle,
        "replace → editor starts no save"
    );
    invoke(&mut flow, FIND);
    assert_eq!(focused(&mut flow).as_ref(), Some(&find));
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Idle,
        "editor → find again starts no save"
    );
    assert_eq!(saves(&flow), 0);

    focus_explorer(&mut flow);
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Saving,
        "find → Explorer starts the save"
    );
    flow.until_sent_with("\"method\":\"files.writeText\"", &["EXTRA=1"]);
    faults.send(release.clone());
    saved(&mut flow, "the save from the find bar lands");
    assert_eq!(saves(&flow), 1, "leaving the find bar writes once");
    assert!(!pane.read_with(flow.cx, |pane, cx| pane.is_dirty(cx)));

    focus(&mut flow, &editor_focus);
    faults.send(hold);
    flow.cx.simulate_input("MORE=1\n");
    invoke(&mut flow, REPLACE);
    assert_eq!(focused(&mut flow).as_ref(), Some(&replace));
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Idle,
        "editor → replace starts no save"
    );
    focus_explorer(&mut flow);
    assert_eq!(
        save_status(&mut flow, &pane),
        SaveStatus::Saving,
        "replace → Explorer starts the save"
    );
    flow.until_sent_with("\"method\":\"files.writeText\"", &["MORE=1"]);
    faults.send(release);
    saved(&mut flow, "the save from the replace bar lands");
    assert_eq!(saves(&flow), 2, "leaving the replace bar writes once");

    focus(&mut flow, &editor_focus);
    invoke(&mut flow, FIND);
    focus_explorer(&mut flow);
    assert_eq!(save_status(&mut flow, &pane), SaveStatus::Saved);
    assert_eq!(
        saves(&flow),
        2,
        "leaving a clean file's find bar writes nothing"
    );

    focus(&mut flow, &editor_focus);
    flow.cx.simulate_input("discarded\n");
    invoke(&mut flow, FIND);
    let tab = flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .decks
            .active_id()
            .expect("the file tab")
            .to_owned()
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.close_tab(&tab, window, cx)
    });
    flow.cx
        .simulate_prompt_answer(crate::workspace::session_menu::DISCARD_YES);
    flow.cx.run_until_parked();
    assert_eq!(
        saves(&flow),
        2,
        "a tab discarded from its find bar is not saved by that focus loss"
    );
}

#[gpui::test]
fn leaving_the_find_bar_saves_nothing_when_files_save_manually_or_after_typing(
    cx: &mut TestAppContext,
) {
    use super::save_keys::writes;
    use crate::files::editor_pane::FIND;
    use crate::files::saver::SaveStatus;
    use minicode_app_client::rules::settings::EditorSave;
    let Some((mut flow, root, _served)) = project(cx) else {
        return;
    };
    activate(&mut flow);
    for (save, name) in [
        (EditorSave::Manual, "manual.txt"),
        (EditorSave::AfterTyping, "typing.txt"),
    ] {
        let path = format!("{root}/{name}");
        write(&mut flow, &path, "start\n");
        let setup = writes(&flow, &path);
        choose_save(&mut flow, save);
        let pane = click_file(&mut flow, &path);
        flow.cx.simulate_input("typed\n");
        invoke(&mut flow, FIND);
        focus_explorer(&mut flow);
        assert_eq!(save_status(&mut flow, &pane), SaveStatus::Idle, "{save:?}");
        assert_eq!(writes(&flow, &path), setup, "{save:?}");
        assert!(pane.read_with(flow.cx, |pane, cx| pane.is_dirty(cx)));
    }
}
