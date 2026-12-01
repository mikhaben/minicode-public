use super::*;
use gpui::TestAppContext;

#[gpui::test]
fn settings_back_closes_settings_without_popping_the_deck_visit(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated settings history");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let (workspace, cx) = cx.add_window_view(|_, cx| {
        Workspace::new(
            None,
            crate::device::DeviceSettings::load(root.path()),
            None,
            None,
            false,
            cx,
        )
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(window, cx)
    });
    assert!(workspace.read_with(cx, |workspace, _| workspace.can_rail_back()));
    workspace.update_in(cx, |workspace, window, cx| workspace.rail_back(window, cx));
    assert!(workspace.read_with(cx, |workspace, _| workspace.settings_view.is_none()));
}

#[gpui::test]
fn settings_forward_closes_settings_and_follows_the_deck_visit(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("isolated settings forward history");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let (workspace, cx) = cx.add_window_view(|_, cx| {
        let mut workspace = Workspace::new(
            None,
            crate::device::DeviceSettings::load(root.path()),
            None,
            None,
            false,
            cx,
        );
        for id in ["first", "second"] {
            workspace.decks.open_file(
                minicode_app_client::rules::workspace_tabs::new_file_tab(
                    id.into(),
                    &format!("/synthetic/settings-history/{id}.rs"),
                    "/synthetic/settings-history",
                    false,
                    None,
                    None,
                ),
                true,
            );
        }
        assert!(workspace.decks.back());
        workspace
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(window, cx)
    });
    assert!(workspace.read_with(cx, |workspace, _| workspace.can_rail_forward()));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.rail_forward(window, cx)
    });
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.settings_view.is_none());
        assert_eq!(
            workspace.decks.active_file().map(|file| file.path.as_str()),
            Some("/synthetic/settings-history/second.rs")
        );
    });
}

#[gpui::test]
fn settings_opens_with_the_windows_glass(cx: &mut TestAppContext) {
    for glass in [false, true] {
        let root = tempfile::tempdir().expect("isolated settings glass");
        cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
        let (workspace, cx) = cx.add_window_view(|_, cx| {
            Workspace::new(
                None,
                crate::device::DeviceSettings::load(root.path()),
                None,
                None,
                glass,
                cx,
            )
        });
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.open_settings(window, cx)
        });
        let opened = workspace.read_with(cx, |workspace, cx| {
            workspace
                .settings_view
                .as_ref()
                .map(|view| view.read(cx).glass)
        });
        assert_eq!(
            opened,
            Some(glass),
            "settings in a window with glass {glass}"
        );
    }
}
