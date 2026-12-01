use gpui::{AppContext, TestAppContext};

use super::AppearancePage;
use crate::settings::runtime::SettingsRuntime;

#[gpui::test]
fn reopening_the_custom_accent_starts_from_the_chosen_preset(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated appearance settings");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    let page = cx.new(|cx| AppearancePage::new(runtime.store, cx));
    let preset = minicode_theme::ACCENT_PRESETS
        .iter()
        .filter_map(|preset| preset.color)
        .next_back()
        .expect("an accent preset with a colour");
    let rgb = u32::from(preset.r) << 16 | u32::from(preset.g) << 8 | u32::from(preset.b);
    page.update(cx, |page, cx| {
        page.toggle_custom(cx);
        page.toggle_custom(cx);
        page.prefs.accent = Some(format!("#{rgb:06x}"));
        page.commit(cx);
        page.toggle_custom(cx);
        assert_eq!(page.custom.read(cx).color(), rgb);
    });
}

#[gpui::test]
fn every_input_caret_takes_the_picked_accent(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated appearance settings");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    let page = cx.new(|cx| AppearancePage::new(runtime.store, cx));
    for preset in minicode_theme::ACCENT_PRESETS
        .iter()
        .filter_map(|preset| preset.color)
    {
        page.update(cx, |page, cx| {
            page.prefs.accent = Some(format!("#{:02x}{:02x}{:02x}", preset.r, preset.g, preset.b));
            page.commit(cx);
        });
        cx.read(|cx| {
            let theme = minicode_ui::theme::theme(cx);
            assert_eq!(cx.global::<minicode_ui::FieldColors>().caret, theme.accent);
        });
    }
}

#[gpui::test]
fn restore_defaults_resets_every_appearance_row_and_its_managed_photo(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated appearance reset");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    std::fs::create_dir_all(&runtime.backgrounds).expect("photo directory");
    let photo = runtime.backgrounds.join("reset-photo.png");
    image::RgbaImage::new(2, 2)
        .save(&photo)
        .expect("managed photo");
    let page = cx.new(|cx| AppearancePage::new(runtime.store.clone(), cx));
    let picked = minicode_theme::ACCENT_PRESETS
        .iter()
        .filter_map(|preset| preset.color)
        .next_back()
        .expect("an accent preset with a colour");
    page.update(cx, |page, cx| {
        let prefs = &mut page.prefs;
        prefs.hue = 123;
        prefs.saturation = 31;
        prefs.lightness = 2;
        prefs.accent = Some(format!("#{:02x}{:02x}{:02x}", picked.r, picked.g, picked.b));
        prefs.transcript_layout = "full".into();
        prefs.transcript_anchor = false;
        prefs.show_changes_card = false;
        prefs.background_path = photo.to_string_lossy().into_owned();
        prefs.background_scope = "empty".into();
        prefs.background_effect = "dither".into();
        prefs.empty_opacity = 0.4;
        prefs.session_opacity = 0.5;
        prefs.sidebar_opacity = 0.6;
        prefs.blur = 9;
        prefs.body_glass = !super::Preferences::default().body_glass;
        prefs.ui_scale = 1.5;
        prefs.show_excluded_files = true;
        prefs.clock = "24h".into();
        prefs.orb_style = "rings".into();
        prefs.vivid_status = true;
        prefs.sessions_in = super::SESSIONS_IN_EXPLORER.into();
        page.commit(cx);
        super::Local::write(&runtime.store, super::local::DIFF_VIEWER, "unified", cx)
            .expect("diff preference");
        page.restore_defaults(cx);
        let expected = super::Preferences {
            transcript_layout: "full".into(),
            transcript_anchor: false,
            show_changes_card: false,
            ..Default::default()
        };
        assert_eq!(page.prefs, expected);
    });
    cx.run_until_parked();
    assert!(!photo.exists(), "reset removes its managed photo");
    assert_eq!(super::Local::load(&runtime.store).diff_viewer, "editor");
    assert_eq!(
        super::Preferences::load(&runtime.store.borrow()).expect("saved"),
        page.read_with(cx, |page, _| page.prefs.clone())
    );
}

#[gpui::test]
fn a_photo_preview_fills_its_card_and_remove_clears_the_image(cx: &mut TestAppContext) {
    use crate::settings::view::control_tests::click;
    let root = tempfile::tempdir().expect("synthetic photo root");
    let path = root.path().join("photo.png");
    image::RgbaImage::new(2, 2)
        .save(&path)
        .expect("synthetic image");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    let (page, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        let mut page = AppearancePage::new(runtime.store, cx);
        page.prefs.background_path = path.to_string_lossy().into_owned();
        page
    });
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(2400.)));
    cx.simulate_a11y_activation();
    minicode_launch::testing::render_frame(cx);
    let preview = cx
        .debug_bounds("chat-background-preview")
        .expect("the full-card preview");
    assert!(preview.size.width > gpui::px(600.));
    assert_eq!(preview.size.height, gpui::px(144.));
    click(cx, "Remove");
    assert!(page.read_with(cx, |page, _| page.prefs.background_path.is_empty()));
}

#[gpui::test]
fn the_photo_button_disables_during_the_picker_and_reenables_after_cancel(cx: &mut TestAppContext) {
    use crate::settings::view::control_tests::click;
    let root = tempfile::tempdir().expect("isolated appearance preferences");
    cx.update(|cx| {
        crate::settings::runtime::init(root.path(), cx);
        minicode_ui::locator::start_locating(cx);
    });
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    let (_, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        AppearancePage::new(runtime.store, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(2400.)));
    cx.simulate_a11y_activation();
    click(cx, "Photo");
    assert!(cx.did_prompt_for_paths());
    assert!(
        minicode_launch::testing::locate(
            cx,
            &minicode_ui::locator::Find::Id("choose-background".into()),
            Some(minicode_ui::locator::Target::Press)
        )
        .is_none(),
        "a second import cannot start while picking"
    );
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert!(
        minicode_launch::testing::locate(
            cx,
            &minicode_ui::locator::Find::Id("choose-background".into()),
            Some(minicode_ui::locator::Target::Press)
        )
        .is_some()
    );
}

#[gpui::test]
fn the_orb_style_is_saved_normalised_installed_and_reset_by_restore_defaults(
    cx: &mut TestAppContext,
) {
    use minicode_ui::{OrbFamily, orb_family};
    let root = tempfile::tempdir().expect("isolated appearance settings");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    assert_eq!(cx.update(|cx| orb_family(cx)), OrbFamily::Dots);
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    let page = cx.new(|cx| AppearancePage::new(runtime.store.clone(), cx));
    page.update(cx, |page, cx| {
        page.prefs.orb_style = "lattice".into();
        page.prefs.vivid_status = true;
        page.commit(cx);
    });
    assert_eq!(cx.update(|cx| orb_family(cx)), OrbFamily::Lattice);
    let stored: serde_json::Value = serde_json::from_str(
        runtime
            .store
            .borrow()
            .get(super::STORAGE_KEY)
            .expect("saved appearance"),
    )
    .expect("appearance json");
    assert_eq!(stored["orbStyle"], "lattice");
    assert_eq!(stored["vividStatus"], true);
    assert!(
        super::Preferences::load(&runtime.store.borrow())
            .expect("reloaded appearance")
            .vivid_status
    );
    page.update(cx, |page, cx| {
        page.prefs.orb_style = "sparkles".into();
        page.commit(cx);
        assert_eq!(page.prefs.orb_style, "dots");
        assert!(
            page.prefs.vivid_status,
            "an invalid orb style preserves the tint preference"
        );
        page.prefs.orb_style = "rings".into();
        page.commit(cx);
        page.restore_defaults(cx);
        assert_eq!(page.prefs.orb_style, "dots");
        assert!(!page.prefs.vivid_status);
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| orb_family(cx)), OrbFamily::Dots);
    let saved = super::Preferences::load(&runtime.store.borrow()).expect("saved reset");
    assert_eq!(saved.orb_style, "dots");
    assert!(!saved.vivid_status);
}

#[gpui::test]
fn the_display_group_offers_dots_rings_and_lattice(cx: &mut TestAppContext) {
    use crate::settings::view::control_tests::click;
    let root = tempfile::tempdir().expect("isolated appearance settings");
    cx.update(|cx| {
        crate::settings::runtime::init(root.path(), cx);
        minicode_ui::locator::start_locating(cx);
    });
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    let (page, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        AppearancePage::new(runtime.store, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(2400.)));
    cx.simulate_a11y_activation();
    click(cx, "Rings");
    assert_eq!(
        page.read_with(cx, |page, _| page.prefs.orb_style.clone()),
        "rings"
    );
    assert_eq!(
        cx.update(|_, cx| minicode_ui::orb_family(cx)),
        minicode_ui::OrbFamily::Rings
    );
}

#[gpui::test]
fn a_file_saved_with_the_colored_status_orbs_key_loads_with_vivid_status_off(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().expect("isolated appearance settings");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
    runtime
        .store
        .borrow_mut()
        .set(
            super::STORAGE_KEY,
            r#"{"coloredStatusOrbs":true,"orbStyle":"rings"}"#,
        )
        .expect("an older appearance file");
    let loaded = super::Preferences::load(&runtime.store.borrow()).expect("it still loads");
    assert!(!loaded.vivid_status);
    assert_eq!(loaded.orb_style, "rings");
}
