use super::local::{Local, NOTES};
use crate::settings::runtime::{SettingsRuntime, init};
use gpui::TestAppContext;

#[test]
fn malformed_local_flags_are_false_but_absent_flags_keep_the_default() {
    let root = tempfile::tempdir().expect("isolated settings");
    let store = std::rc::Rc::new(std::cell::RefCell::new(
        crate::device::DeviceSettings::load(root.path()),
    ));
    assert!(Local::load(&store).notes);
    for value in ["", "unknown", "0", "false", "1", "true"] {
        store
            .borrow_mut()
            .set(NOTES, value)
            .expect("synthetic flag");
        assert_eq!(
            Local::load(&store).notes,
            matches!(value, "1" | "true"),
            "{value:?}"
        );
    }
}

#[gpui::test]
fn notes_visibility_changes_only_after_the_device_preference_was_saved(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated settings");
    cx.update(|cx| init(root.path(), cx));
    let store = cx.read(|cx| cx.global::<SettingsRuntime>().store.clone());
    cx.update(|cx| Local::write(&store, NOTES, "0", cx).expect("saved flag"));
    assert!(!cx.read(|cx| cx.global::<Local>().notes));
    assert_eq!(store.borrow().get(NOTES), Some("0"));
    let again = crate::device::DeviceSettings::load(&root.path().join("preferences"));
    assert_eq!(again.get(NOTES), Some("0"));
}

#[gpui::test]
fn a_refused_device_write_does_not_pretend_the_toggle_was_saved(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated settings");
    cx.update(|cx| init(root.path(), cx));
    let blocked = root.path().join("not-a-folder");
    std::fs::write(&blocked, "synthetic obstruction").expect("block settings directory");
    let store = std::rc::Rc::new(std::cell::RefCell::new(
        crate::device::DeviceSettings::load(&blocked),
    ));
    let before = cx.read(|cx| cx.global::<Local>().clone());
    let failure = cx.update(|cx| Local::write(&store, NOTES, "0", cx));
    assert!(failure.is_err());
    assert_eq!(cx.read(|cx| cx.global::<Local>().clone()), before);
    assert_eq!(store.borrow().get(NOTES), None);
}

#[test]
fn local_controls_read_the_react_flags_and_keep_follow_up_and_undo_separate() {
    let root = tempfile::tempdir().expect("isolated settings");
    let mut store = crate::device::DeviceSettings::load(root.path());
    store.set(NOTES, "false").expect("note flag");
    store
        .set(crate::device::FOLLOW_UP, "queue")
        .expect("follow up");
    store.set(crate::device::UNDO_SEND, "0").expect("undo send");
    let store = std::rc::Rc::new(std::cell::RefCell::new(store));
    let prefs = Local::load(&store);
    assert!(!prefs.notes);
    assert_eq!(prefs.follow_up, "queue");
    assert!(!prefs.undo_send);
}

struct ChatHost(gpui::Entity<super::chat::Chat>);

impl gpui::Render for ChatHost {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        gpui::div().size_full().child(self.0.clone())
    }
}

fn save_mode_page_after_typing<'a>(
    fixture: &crate::settings::flow_tests::Fixture,
    root: &std::path::Path,
    cx: &'a mut TestAppContext,
) -> (
    gpui::Entity<ChatHost>,
    gpui::Entity<super::data::Data>,
    &'a mut gpui::VisualTestContext,
) {
    use crate::settings::flow_tests::until;
    use gpui::AppContext;
    use minicode_connection::minicode_protocol::backend::{
        ClientDocumentUpdate, ClientDocumentUpdateParams,
    };
    fixture
        .faults()
        .call::<ClientDocumentUpdate>(ClientDocumentUpdateParams {
            key: "settings".into(),
            entry: "editor.autosave".into(),
            value: true.into(),
            app: None,
        });
    cx.update(|cx| init(root, cx));
    let store = cx.read(|cx| cx.global::<SettingsRuntime>().store.clone());
    let machine = fixture.machine.clone();
    let (page, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        let page =
            cx.new(|cx| super::chat::Chat::new(Some(machine), store, Default::default(), cx));
        ChatHost(page)
    });
    cx.simulate_resize(gpui::size(gpui::px(960.), gpui::px(3200.)));
    let shared = cx.update(|_, cx| super::data::Data::shared(fixture.machine.clone(), cx));
    until(cx, "the machine's editor settings load", |cx| {
        shared.read(cx).app_loaded
    });
    (page, shared, cx)
}

#[gpui::test]
fn each_save_choice_persists_on_the_machine_and_an_older_autosave_preference_reads_as_after_typing(
    cx: &mut TestAppContext,
) {
    use crate::files::editor_pane::EditorPane;
    use crate::settings::flow_tests::{Fixture, until};
    use crate::settings::view::control_tests::press;
    use gpui::AppContext;
    use minicode_app_client::rules::settings::EditorSave;
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated settings");
    let (page, shared, cx) = save_mode_page_after_typing(&fixture, root.path(), cx);
    assert_eq!(
        shared.read_with(cx, |data, _| data.values().app.editor_save()),
        EditorSave::AfterTyping,
        "a machine whose stored editor.autosave is true keeps saving after typing stops"
    );

    for (option, save) in [
        ("save-mode-option-2", EditorSave::OnFocusLoss),
        ("save-mode-option-1", EditorSave::AfterTyping),
        ("save-mode-option-0", EditorSave::Manual),
        ("save-mode-option-2", EditorSave::OnFocusLoss),
    ] {
        press(cx, option);
        until(cx, "the choice is saved on the machine", |cx| {
            let data = shared.read(cx);
            data.pending.is_empty() && data.values().app.editor_save() == save
        });
        let fresh =
            cx.update(|_, cx| cx.new(|cx| super::data::Data::new(fixture.machine.clone(), cx)));
        until(cx, "a fresh read of the machine's settings", |cx| {
            fresh.read(cx).app_loaded
        });
        assert_eq!(
            fresh.read_with(cx, |data, _| data.values().app.editor_save()),
            save
        );
    }
    let updates = fixture.calls("client.document.update");
    let last: Vec<_> = updates
        .iter()
        .rev()
        .take(2)
        .map(|frame| {
            (
                frame["params"]["entry"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                frame["params"]["value"].clone(),
            )
        })
        .collect();
    assert_eq!(
        last,
        vec![
            ("editor.saveOnFocusLoss".to_owned(), true.into()),
            ("editor.autosave".to_owned(), false.into()),
        ],
        "On focus loss clears the typing autosave before setting its own flag"
    );

    let (pane, pane_cx) = cx.add_window_view(|window, cx| {
        EditorPane::new(
            fixture.machine.clone(),
            "/Users/demo/code/minicode/src/main.ts".into(),
            "/Users/demo/code/minicode".into(),
            None,
            window,
            cx,
        )
    });
    until(pane_cx, "a file opened after the choice follows it", |cx| {
        pane.read(cx)
            .saver()
            .is_some_and(|saver| saver.read(cx).settings().save == EditorSave::OnFocusLoss)
    });
    drop(page);
}

#[gpui::test]
fn a_refused_second_write_when_choosing_on_focus_loss_leaves_manual_and_names_the_failure(
    cx: &mut TestAppContext,
) {
    use crate::settings::flow_tests::{Fixture, until};
    use crate::settings::view::control_tests::press;
    use gpui::AppContext;
    use minicode_app_client::rules::settings::EditorSave;
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated settings");
    let (page, shared, cx) = save_mode_page_after_typing(&fixture, root.path(), cx);
    fixture.faults().send(serde_json::json!({
        "action": "fail",
        "method": "client.document.update",
        "match": { "entry": "editor.saveOnFocusLoss" },
        "error": crate::support::mock_fault::wire_error("unavailable", "Settings storage is busy")
    }));

    press(cx, "save-mode-option-2");
    until(cx, "both writes of the choice finish", |cx| {
        shared.read(cx).pending.is_empty()
    });
    shared.read_with(cx, |data, _| {
        assert_eq!(
            data.values().app.editor_save(),
            EditorSave::Manual,
            "a half-written choice falls back to saving only on ⌘S, never to a mode nobody chose"
        );
        assert_eq!(data.error_key, Some("editor.saveOnFocusLoss"));
        assert!(
            data.error
                .as_deref()
                .is_some_and(|error| error.contains("Settings storage is busy")),
            "{:?}",
            data.error
        );
    });
    let fresh = cx.update(|_, cx| cx.new(|cx| super::data::Data::new(fixture.machine.clone(), cx)));
    until(cx, "a fresh read of the machine's settings", |cx| {
        fresh.read(cx).app_loaded
    });
    assert_eq!(
        fresh.read_with(cx, |data, _| data.values().app.editor_save()),
        EditorSave::Manual
    );
    drop(page);
}
