use crate::settings::flow_tests::{Fixture, until};
use gpui::{Focusable, TestAppContext};
use minicode_connection::minicode_protocol::HarnessId;

#[gpui::test]
fn enter_in_the_cli_path_dialog_saves_the_typed_executable(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    cx.update(minicode_ui::field::bind_keys);
    let (page, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        super::ProvidersPage::new(fixture.machine.clone(), HarnessId::new("codex"), cx)
    });
    until(cx, "provider state loaded", |cx| {
        let page = page.read(cx);
        page.loaded && !page.busy
    });
    page.update_in(cx, |page, window, cx| {
        page.open_path(super::cards::PathTarget::Cli, window, cx);
        page.path
            .update(cx, |field, cx| field.set_text("/synthetic/bin/codex", cx));
    });
    cx.run_until_parked();
    minicode_launch::testing::render_frame(cx);
    assert!(
        cx.update(|window, cx| page.read(cx).path.focus_handle(cx).is_focused(window)),
        "the path field keeps focus in the open dialog"
    );
    cx.simulate_keystrokes("enter");
    until(cx, "the Enter save reaches settings", |_| {
        !fixture.calls("settings.set").is_empty()
    });
    until(cx, "the dialog closes after saving", |cx| {
        let page = page.read(cx);
        !page.busy && page.dialog.is_none()
    });
    assert!(page.read_with(cx, |page, _| {
        page.settings
            .values()
            .daemon
            .providers_binary_paths
            .get(&HarnessId::new("codex"))
            .is_some_and(|path| path == "/synthetic/bin/codex")
    }));
}

#[gpui::test]
fn a_saving_model_picker_switch_flips_at_once_and_leaves_the_card_usable(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    cx.update(minicode_ui::locator::start_locating);
    let (page, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        super::ProvidersPage::new(fixture.machine.clone(), HarnessId::new("codex"), cx)
    });
    until(cx, "provider state loaded", |cx| {
        let page = page.read(cx);
        page.loaded && !page.busy
    });
    let faults = fixture.faults();
    faults.send(serde_json::json!({
        "action": "hold",
        "method": "settings.set",
        "match": {"key": "models.pickerHidden"},
    }));
    let shown = page.read_with(cx, |page, _| {
        !page
            .settings
            .values()
            .daemon
            .models_picker_hidden
            .contains(&HarnessId::new("codex"))
    });
    crate::settings::view::control_tests::press(cx, "cli-in-picker");
    until(cx, "the switch write reaches the machine", |_| {
        !fixture.calls("settings.set").is_empty()
    });
    page.read_with(cx, |page, _| {
        assert!(!page.busy, "the card's other controls stay usable");
        assert_eq!(page.toggled("cli-in-picker", shown), !shown);
    });
    faults.send(serde_json::json!({"action": "release", "method": "settings.set"}));
    until(cx, "the switch write settles", |cx| {
        page.read(cx).toggles.is_empty()
    });
    assert!(page.read_with(cx, |page, _| page.error.is_none()));
}
