use super::*;
use crate::settings::flow_tests::{Fixture, until};
use gpui::TestAppContext;
use minicode_app_client::rules::settings::EditorSave;

#[gpui::test]
fn the_replace_shortcut_opens_the_replacement_field_ready_for_typing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    cx.update(minicode_editor::element::bind_keys);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        EditorPane::new(
            fixture.machine.clone(),
            "/Users/demo/code/minicode/src/main.ts".into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    cx.simulate_a11y_activation();
    until(cx, "source editor loaded", |cx| {
        pane.read(cx).editor().is_some()
    });
    let editor = pane.read_with(cx, |pane, _| pane.editor().expect("editor").clone());
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    cx.simulate_keystrokes("cmd-alt-f");
    assert!(editor.read_with(cx, |editor, _| editor.search_panel_open()));
    assert_eq!(
        crate::files::keyboard::focused(cx).map(|control| control.name),
        Some("Replace".into())
    );
    cx.simulate_input("replacement text");
    assert_eq!(
        editor.read_with(cx, |editor, _| editor
            .search_query()
            .expect("query")
            .replace
            .clone()),
        "replacement text"
    );
}

#[gpui::test]
fn the_visible_source_editor_accepts_real_typing_and_keyboard_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    cx.update(minicode_editor::element::bind_keys);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        EditorPane::new(
            fixture.machine.clone(),
            "/Users/demo/code/minicode/src/main.ts".into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(960.), px(600.)));
    until(cx, "source editor loaded", |cx| {
        pane.read(cx).editor().is_some()
    });
    let editor = pane.read_with(cx, |pane, _| pane.editor().expect("editor").clone());
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("const controlAudit = true;\n");
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.model().text()),
        "const controlAudit = true;\n"
    );
}

#[gpui::test]
fn switching_autosave_off_stops_an_open_files_pending_save_and_format_follows_too(
    cx: &mut TestAppContext,
) {
    use crate::files::saver::AUTOSAVE_DELAY;
    use crate::settings::remaining::data::Data;
    use minicode_app_client::rules::settings::{AppSettingChange, EditorSave};
    let fixture = Fixture::new(cx);
    cx.update(minicode_editor::element::bind_keys);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        EditorPane::new(
            fixture.machine.clone(),
            "/Users/demo/code/minicode/src/main.ts".into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    until(cx, "source editor loaded", |cx| {
        pane.read(cx).saver().is_some()
    });
    let shared = cx.update(|_, cx| Data::shared(fixture.machine.clone(), cx));
    let saver = pane.read_with(cx, |pane, _| pane.saver().expect("saver").clone());
    let set = |cx: &mut gpui::VisualTestContext, change: AppSettingChange| {
        shared.update(cx, |data, cx| data.set_app(change, cx));
    };
    until(cx, "the machine's settings load", |cx| {
        shared.read(cx).app_loaded
    });
    for change in EditorSave::AfterTyping.changes() {
        set(cx, change);
    }
    set(cx, AppSettingChange::EditorFormatOnSave(false));
    until(cx, "the open file follows both settings", |cx| {
        saver.read(cx).settings()
            == crate::files::saver::SaveSettings {
                format_on_save: false,
                save: EditorSave::AfterTyping,
            }
    });

    let editor = pane.read_with(cx, |pane, _| pane.editor().expect("editor").clone());
    editor.update(cx, |editor, cx| {
        editor.update_model(cx, |model| {
            model.edit(
                vec![(0..0, "// pending\n".into())],
                minicode_editor::Selection::new(0, 0),
                minicode_editor::EditKind::Input,
            )
        })
    });
    cx.run_until_parked();
    for change in EditorSave::Manual.changes() {
        set(cx, change);
    }
    until(cx, "the open file sees Manual", |cx| {
        saver.read(cx).settings().save == EditorSave::Manual
    });
    let writes = fixture.calls("files.writeText").len();
    cx.executor().advance_clock(AUTOSAVE_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(
        fixture.calls("files.writeText").len(),
        writes,
        "no autosave after it is switched off, as React rereads loadAutosave when the timer fires"
    );
    assert!(saver.read_with(cx, |saver, _| saver.is_dirty()));
}

#[gpui::test]
fn the_edit_menus_actions_and_its_find_reach_the_focused_file_editor(cx: &mut TestAppContext) {
    use minicode_ui::field;
    let fixture = Fixture::new(cx);
    cx.update(minicode_editor::element::bind_keys);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        EditorPane::new(
            fixture.machine.clone(),
            "/Users/demo/code/minicode/src/main.ts".into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    until(cx, "source editor loaded", |cx| {
        pane.read(cx).editor().is_some()
    });
    let editor = pane.read_with(cx, |pane, _| pane.editor().expect("editor").clone());
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    let text = |cx: &mut gpui::VisualTestContext| editor.read_with(cx, |e, _| e.model().text());
    let original = text(cx);
    assert!(!original.is_empty());

    cx.dispatch_action(field::SelectAll);
    cx.dispatch_action(field::Cut);
    cx.run_until_parked();
    assert_eq!(text(cx), "", "Edit ▸ Select All then Cut empties the file");
    cx.dispatch_action(field::Undo);
    cx.run_until_parked();
    assert_eq!(text(cx), original, "Edit ▸ Undo restores it");
    cx.dispatch_action(field::Redo);
    cx.run_until_parked();
    assert_eq!(text(cx), "", "Edit ▸ Redo cuts again");
    cx.dispatch_action(field::Paste);
    cx.run_until_parked();
    assert_eq!(text(cx), original, "Edit ▸ Paste puts the cut text back");
    cx.dispatch_action(field::SelectAll);
    cx.dispatch_action(field::Copy);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(original.clone()),
        "Edit ▸ Copy copies the selection"
    );

    cx.dispatch_action(crate::shortcuts::Invoke {
        command: "Editor: Find".into(),
    });
    cx.run_until_parked();
    assert!(
        editor.read_with(cx, |editor, _| editor.search_panel_open()),
        "Edit ▸ Find opens the file's find bar"
    );
}

#[gpui::test]
fn a_customized_find_shortcut_opens_the_file_find_and_the_old_chord_stops(cx: &mut TestAppContext) {
    use crate::shortcuts::{Shortcuts, default_bindings};
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("a scratch settings folder");
    let mut settings = crate::device::DeviceSettings::load(root.path());
    let defaults = Shortcuts::from_defaults(default_bindings());
    let mut custom = defaults.clone();
    custom
        .rebind("Editor: Find", Some("cmd-shift-y".into()), &mut settings)
        .expect("cmd-shift-y is free");
    cx.update(|cx| {
        minicode_editor::element::bind_keys(cx);
        defaults.install(&Shortcuts::default(), cx);
        custom.install(&defaults, cx);
    });
    let (pane, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        EditorPane::new(
            fixture.machine.clone(),
            "/Users/demo/code/minicode/src/main.ts".into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    until(cx, "source editor loaded", |cx| {
        pane.read(cx).editor().is_some()
    });
    let editor = pane.read_with(cx, |pane, _| pane.editor().expect("editor").clone());
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    cx.simulate_keystrokes("cmd-f");
    assert!(
        !editor.read_with(cx, |editor, _| editor.search_panel_open()),
        "the replaced chord no longer opens Find, as React resolves the current keybindings"
    );
    cx.simulate_keystrokes("cmd-shift-y");
    assert!(editor.read_with(cx, |editor, _| editor.search_panel_open()));
}

#[gpui::test]
fn the_editors_change_navigator_find_bar_and_selection_menu_work_from_the_keyboard(
    cx: &mut TestAppContext,
) {
    use crate::files::keyboard::{press, tab_to};
    use minicode_editor::{Editor, EditorLook};
    let theme = minicode_theme::derive_theme(&minicode_theme::DEFAULT_APPEARANCE);
    cx.update(|cx| {
        cx.set_global(theme);
        cx.set_global(minicode_ui::FieldColors::minicode(&theme));
        minicode_editor::element::bind_keys(cx);
        minicode_ui::field::bind_keys(cx);
    });
    let (editor, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        let look = EditorLook::minicode(&theme, "Menlo", "Inter");
        Editor::new(
            "one\ntwo changed\nthree\nfour\nfive changed\n",
            None,
            look,
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(960.), px(600.)));
    cx.simulate_a11y_activation();
    let chat = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sent = chat.clone();
    editor.update(cx, |editor, cx| {
        editor.set_diff(
            Some((
                "one\ntwo\nthree\nfour\nfive\n",
                minicode_editor::diff_mode::DiffKind::Unstaged,
            )),
            cx,
        );
        editor.on_selection_to_chat(move |range, _, _| sent.borrow_mut().push(range));
    });
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();

    press(cx, "Button", "Next change");
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.active_chunk()),
        Some(1)
    );
    press(cx, "Button", "Previous change");
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.active_chunk()),
        Some(0)
    );

    editor.update_in(cx, |editor, window, cx| {
        editor.open_search(false, window, cx)
    });
    cx.run_until_parked();
    let query = |cx: &mut gpui::VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            editor.search_query().cloned().unwrap_or_default()
        })
    };
    press(cx, "Button", "Match Case");
    assert!(query(cx).case_sensitive);
    press(cx, "Button", "Match Whole Word");
    assert!(query(cx).whole_word);
    press(cx, "Button", "Use Regular Expression");
    assert!(query(cx).regexp);
    press(cx, "Button", "Toggle Replace");
    tab_to(cx, "Button", "Replace");
    tab_to(cx, "Button", "All");
    tab_to(cx, "Button", "Next Match");
    tab_to(cx, "Button", "Previous Match");
    press(cx, "Button", "Close");
    assert!(!editor.read_with(cx, |editor, _| editor.search_panel_open()));

    editor.update(cx, |editor, cx| {
        editor.update_model(cx, |model| {
            model.set_selection(minicode_editor::Selection::new(0, 3))
        })
    });
    cx.run_until_parked();
    press(cx, "Button", "Add to chat");
    assert_eq!(
        chat.borrow().len(),
        1,
        "Add to chat sends the selected range"
    );
}

pub(super) const DOTENV: &str = "/Users/demo/code/minicode/.env";

pub(super) fn dotenv_pane<'a>(
    fixture: &Fixture,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut gpui::VisualTestContext) {
    use minicode_connection::minicode_protocol::workspace::{FilesWriteText, WriteTextParams};
    fixture.faults().call::<FilesWriteText>(WriteTextParams {
        path: DOTENV.into(),
        content: "SYNTHETIC_FLAG=off\n".into(),
        expected: None,
    });
    cx.update(minicode_editor::element::bind_keys);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        EditorPane::new(
            fixture.machine.clone(),
            DOTENV.into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    until(cx, "the .env file loaded", |cx| {
        pane.read(cx).editor().is_some()
    });
    let editor = pane.read_with(cx, |pane, _| pane.editor().expect("editor").clone());
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    (pane, cx)
}

pub(super) fn settled(
    pane: &Entity<EditorPane>,
    cx: &mut gpui::VisualTestContext,
    label: &str,
) -> SaveStatus {
    until(cx, label, |cx| {
        pane.read(cx)
            .saver()
            .is_some_and(|saver| saver.read(cx).status() != &SaveStatus::Saving)
    });
    pane.read_with(cx, |pane, cx| {
        pane.saver().expect("saver").read(cx).status().clone()
    })
}

pub(super) fn written(fixture: &Fixture) -> Vec<(String, String, Option<String>)> {
    fixture
        .calls("files.writeText")
        .into_iter()
        .map(|frame| {
            let params = &frame["params"];
            (
                params["path"].as_str().unwrap_or_default().to_owned(),
                params["content"].as_str().unwrap_or_default().to_owned(),
                params["expected"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

#[gpui::test]
fn command_s_in_a_dotenv_file_saves_through_the_editor_keymap_and_repeats_cleanly(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    cx.simulate_input("EXTRA=1\n");
    assert!(pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));

    cx.simulate_keystrokes("cmd-s");
    assert_eq!(settled(&pane, cx, "the first save"), SaveStatus::Saved);
    cx.simulate_keystrokes("cmd-s");
    assert_eq!(settled(&pane, cx, "the repeated save"), SaveStatus::Saved);

    let typed = "EXTRA=1\nSYNTHETIC_FLAG=off\n".to_owned();
    assert_eq!(
        written(&fixture),
        vec![
            (
                DOTENV.to_owned(),
                typed.clone(),
                Some("SYNTHETIC_FLAG=off\n".into())
            ),
            (DOTENV.to_owned(), typed.clone(), Some(typed)),
        ],
        "⌘S writes the typed text against the opened baseline, and again against its own write"
    );
    assert!(!pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
}

pub(super) fn choose_save(
    save: EditorSave,
    fixture: &Fixture,
    pane: &Entity<EditorPane>,
    cx: &mut gpui::VisualTestContext,
) {
    use crate::settings::remaining::data::Data;
    let shared = cx.update(|_, cx| Data::shared(fixture.machine.clone(), cx));
    until(cx, "the machine's settings load", |cx| {
        shared.read(cx).app_loaded
    });
    shared.update(cx, |data, cx| {
        for change in save.changes() {
            data.set_app(change, cx);
        }
    });
    until(cx, "the open file follows the chosen save", |cx| {
        pane.read(cx)
            .saver()
            .is_some_and(|saver| saver.read(cx).settings().save == save)
    });
}

fn save_on_focus_loss(
    fixture: &Fixture,
    pane: &Entity<EditorPane>,
    cx: &mut gpui::VisualTestContext,
) {
    choose_save(EditorSave::OnFocusLoss, fixture, pane, cx);
}

pub(super) fn reactivate(cx: &mut gpui::VisualTestContext) {
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

pub(super) fn text(pane: &Entity<EditorPane>, cx: &mut gpui::VisualTestContext) -> String {
    pane.read_with(cx, |pane, cx| {
        pane.editor().expect("editor").read(cx).model().text()
    })
}

pub(super) fn disk(fixture: &Fixture) -> String {
    use minicode_connection::minicode_protocol::workspace::{FileParams, FilesReadText};
    fixture
        .faults()
        .call::<FilesReadText>(FileParams {
            path: DOTENV.into(),
        })
        .content
}

#[gpui::test]
fn on_focus_loss_saves_once_when_the_window_loses_focus_and_its_find_bar_still_counts_as_the_file(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    save_on_focus_loss(&fixture, &pane, cx);
    cx.simulate_input("EXTRA=1\n");
    cx.dispatch_action(crate::shortcuts::Invoke {
        command: FIND.into(),
    });
    cx.run_until_parked();
    assert!(pane.read_with(cx, |pane, cx| {
        pane.editor().expect("editor").read(cx).search_panel_open()
    }));
    assert!(
        written(&fixture).is_empty(),
        "moving into the file's own find bar is not leaving it"
    );

    cx.deactivate_window();
    assert_eq!(settled(&pane, cx, "the focus-loss save"), SaveStatus::Saved);
    reactivate(cx);
    cx.deactivate_window();
    assert_eq!(
        written(&fixture),
        vec![(
            DOTENV.to_owned(),
            "EXTRA=1\nSYNTHETIC_FLAG=off\n".to_owned(),
            Some("SYNTHETIC_FLAG=off\n".into())
        )],
        "one write for the edit; leaving a clean file writes nothing"
    );
    assert_eq!(disk(&fixture), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
}

#[gpui::test]
fn a_refused_focus_loss_save_keeps_the_typed_text_and_command_s_retries_it(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    save_on_focus_loss(&fixture, &pane, cx);
    fixture.faults().send(serde_json::json!({
        "action": "fail",
        "method": "files.writeText",
        "error": crate::support::mock_fault::wire_error("forbidden", "Permission denied: .env is read-only")
    }));
    cx.simulate_input("EXTRA=1\n");
    cx.deactivate_window();
    assert_eq!(
        settled(&pane, cx, "the refused save"),
        SaveStatus::Failed {
            message: "Permission denied: .env is read-only".into(),
            conflict: false
        }
    );
    assert_eq!(text(&pane, cx), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    assert!(pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
    assert_eq!(disk(&fixture), "SYNTHETIC_FLAG=off\n");

    reactivate(cx);
    cx.simulate_keystrokes("cmd-s");
    assert_eq!(settled(&pane, cx, "the retried save"), SaveStatus::Saved);
    assert_eq!(disk(&fixture), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    assert!(!pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
}

#[gpui::test]
fn typing_during_a_held_focus_loss_save_stays_unsaved_and_leaving_again_does_not_repeat_it(
    cx: &mut TestAppContext,
) {
    use minicode_connection::minicode_protocol::workspace::{FileParams, FilesReadText};
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    save_on_focus_loss(&fixture, &pane, cx);
    let faults = fixture.faults();
    faults.send(serde_json::json!({ "action": "hold", "method": "files.writeText" }));
    cx.simulate_input("A=1\n");
    cx.deactivate_window();
    until(cx, "the focus-loss write is sent", |_| {
        !fixture.calls("files.writeText").is_empty()
    });
    let read_after_write = cx.read(|cx| {
        fixture.machine.request::<FilesReadText>(
            FileParams {
                path: DOTENV.into(),
            },
            cx,
        )
    });
    let while_held = cx
        .foreground_executor()
        .block_test(read_after_write)
        .expect("the mock answers a read after receiving the write on the same connection");
    assert_eq!(while_held.content, "SYNTHETIC_FLAG=off\n");
    reactivate(cx);
    cx.deactivate_window();
    assert_eq!(
        written(&fixture).len(),
        1,
        "leaving again while revision N is being written does not write N twice"
    );

    reactivate(cx);
    cx.simulate_input("B=2\n");
    faults.send(serde_json::json!({ "action": "release", "method": "files.writeText" }));
    assert_eq!(settled(&pane, cx, "write N lands"), SaveStatus::Saved);
    assert_eq!(disk(&fixture), "A=1\nSYNTHETIC_FLAG=off\n");
    assert!(
        pane.read_with(cx, |pane, cx| pane.is_dirty(cx)),
        "write N must not mark the newer N+1 text clean"
    );

    cx.deactivate_window();
    assert_eq!(settled(&pane, cx, "write N+1 lands"), SaveStatus::Saved);
    assert_eq!(disk(&fixture), "A=1\nB=2\nSYNTHETIC_FLAG=off\n");
    assert_eq!(
        written(&fixture),
        vec![
            (
                DOTENV.to_owned(),
                "A=1\nSYNTHETIC_FLAG=off\n".into(),
                Some("SYNTHETIC_FLAG=off\n".into()),
            ),
            (
                DOTENV.to_owned(),
                "A=1\nB=2\nSYNTHETIC_FLAG=off\n".into(),
                Some("A=1\nSYNTHETIC_FLAG=off\n".into()),
            ),
        ],
        "each revision is written once, and N+1 is written against N"
    );
    assert!(!pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
}

#[gpui::test]
fn on_focus_loss_never_overwrites_a_dotenv_changed_on_disk(cx: &mut TestAppContext) {
    use minicode_connection::minicode_protocol::workspace::{FilesWriteText, WriteTextParams};
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    save_on_focus_loss(&fixture, &pane, cx);
    cx.simulate_input("EXTRA=1\n");
    fixture.faults().call::<FilesWriteText>(WriteTextParams {
        path: DOTENV.into(),
        content: "SYNTHETIC_FLAG=external\n".into(),
        expected: None,
    });
    cx.deactivate_window();
    let status = settled(&pane, cx, "the focus-loss save answers");
    assert!(
        matches!(
            status,
            SaveStatus::Idle | SaveStatus::Failed { conflict: true, .. }
        ),
        "{status:?}"
    );
    assert_eq!(disk(&fixture), "SYNTHETIC_FLAG=external\n");
    assert_eq!(text(&pane, cx), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    assert!(pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
}

fn finish_the_first_disk_check(
    fixture: &Fixture,
    pane: &Entity<EditorPane>,
    cx: &mut gpui::VisualTestContext,
) {
    use crate::files::saver::DISK_RELOAD_DELAY;
    let reads = fixture.calls("files.readText").len();
    until(cx, "the first stat schedules a reload", |cx| {
        pane.read(cx)
            .saver()
            .expect("saver")
            .read(cx)
            .disk_reload_scheduled()
    });
    cx.executor().advance_clock(DISK_RELOAD_DELAY);
    until(cx, "the first stat's reload is sent", |_| {
        fixture.calls("files.readText").len() > reads
    });
}

#[gpui::test]
fn after_typing_stops_saves_after_the_last_edit_and_a_refused_command_s_keeps_the_timer(
    cx: &mut TestAppContext,
) {
    use crate::files::saver::AUTOSAVE_DELAY;
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    choose_save(EditorSave::AfterTyping, &fixture, &pane, cx);
    finish_the_first_disk_check(&fixture, &pane, cx);
    let refuse = |fixture: &Fixture| {
        fixture.faults().send(serde_json::json!({
            "action": "fail",
            "method": "files.writeText",
            "error": crate::support::mock_fault::wire_error("forbidden", "Permission denied: .env is read-only")
        }))
    };

    cx.simulate_input("A=1\n");
    cx.deactivate_window();
    assert!(
        written(&fixture).is_empty(),
        "After typing stops waits for its timer, not for focus loss"
    );
    reactivate(cx);
    cx.executor().advance_clock(AUTOSAVE_DELAY);
    assert_eq!(settled(&pane, cx, "the timed save"), SaveStatus::Saved);
    assert_eq!(disk(&fixture), "A=1\nSYNTHETIC_FLAG=off\n");

    refuse(&fixture);
    cx.simulate_input("B=2\n");
    cx.simulate_keystrokes("cmd-s");
    assert!(matches!(
        settled(&pane, cx, "⌘S over a pending timer is refused"),
        SaveStatus::Failed {
            conflict: false,
            ..
        }
    ));
    cx.executor().advance_clock(AUTOSAVE_DELAY);
    until(cx, "the rescheduled timer saves the edit", |cx| {
        pane.read(cx)
            .saver()
            .is_some_and(|saver| saver.read(cx).status() == &SaveStatus::Saved)
    });
    assert_eq!(disk(&fixture), "A=1\nB=2\nSYNTHETIC_FLAG=off\n");

    refuse(&fixture);
    cx.simulate_input("C=3\n");
    cx.executor().advance_clock(AUTOSAVE_DELAY);
    assert!(matches!(
        settled(&pane, cx, "the timed save is refused"),
        SaveStatus::Failed {
            conflict: false,
            ..
        }
    ));
    let writes = written(&fixture).len();
    cx.executor().advance_clock(AUTOSAVE_DELAY * 3);
    cx.run_until_parked();
    assert_eq!(
        written(&fixture).len(),
        writes,
        "a refused timed save waits for the next edit instead of looping"
    );
    assert!(pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
    cx.simulate_input("D=4\n");
    cx.executor().advance_clock(AUTOSAVE_DELAY);
    until(cx, "the next edit's timer saves everything", |cx| {
        pane.read(cx)
            .saver()
            .is_some_and(|saver| saver.read(cx).status() == &SaveStatus::Saved)
    });
    assert_eq!(disk(&fixture), "A=1\nB=2\nC=3\nD=4\nSYNTHETIC_FLAG=off\n");
    assert!(!pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
}

#[gpui::test]
fn on_focus_loss_starts_no_typing_timer(cx: &mut TestAppContext) {
    use crate::files::saver::AUTOSAVE_DELAY;
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    save_on_focus_loss(&fixture, &pane, cx);
    finish_the_first_disk_check(&fixture, &pane, cx);
    cx.simulate_input("EXTRA=1\n");
    cx.executor().advance_clock(AUTOSAVE_DELAY * 3);
    cx.run_until_parked();
    assert!(
        written(&fixture).is_empty(),
        "no write while the file keeps focus"
    );
    cx.deactivate_window();
    assert_eq!(settled(&pane, cx, "the focus-loss save"), SaveStatus::Saved);
    assert_eq!(written(&fixture).len(), 1);
}
