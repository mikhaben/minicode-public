use super::*;
use minicode_connection::minicode_protocol::sessions::WorkspaceMode;

pub(super) fn fit_popup_before_input(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    minicode_launch::testing::render_frame(cx);
    cx.update(|window, cx| {
        window.bounds_changed(cx);
    });
    minicode_launch::testing::render_frame(cx);
    let row = cx
        .debug_bounds("workspace-New worktree")
        .expect("the fitted choice");
    cx.update(|window, _| {
        assert_eq!(window.viewport_size(), window.bounds().size);
        assert!(
            gpui::Bounds::new(gpui::Point::default(), window.viewport_size())
                .contains(&row.center()),
            "the choice is inside the fitted viewport"
        );
        assert!(window.is_window_active(), "the popup receives real input");
    });
}

#[gpui::test]
fn copied_message_metadata_pastes_text_and_embedded_files_into_quick_composer(
    cx: &mut TestAppContext,
) {
    let Some((view, cx, calls, served)) = mount(cx) else {
        return;
    };
    view.update_in(cx, |view, window, cx| {
        window.activate_window();
        view.focus_prompt(window, cx);
    });
    cx.write_to_clipboard(gpui::ClipboardItem::new_string_with_json_metadata(
        "Message".into(),
        serde_json::json!({"text":"Message", "minicodeFiles":[
            {"name":"restored.txt", "mimeType":"text/plain", "bytes":[104,105]}
        ]}),
    ));
    cx.simulate_keystrokes("cmd-v");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.files().len(), 1, "metadata files join the quick draft");
        assert_eq!(&**view.files()[0].read().expect("held file"), b"hi");
        assert_eq!(view.prompt().read(cx).text(), "Message");
    });
    assert_eq!(calls.borrow().dismissed, 0);
    assert!(served.creates().is_empty());
}

#[gpui::test]
fn explicitly_picking_the_same_project_resets_its_quick_workspace_without_losing_the_prompt(
    cx: &mut TestAppContext,
) {
    let Some((view, cx, calls, served)) = mount(cx) else {
        return;
    };
    cx.update(|window, cx| {
        window.activate_window();
        cx.set_reduce_motion(true);
    });
    until(&view, cx, "the git controls load", |view| {
        view.git_enabled().then_some(())
    });
    served.proxy.hold_answers(true);
    click(cx, "quick-workspace".into());
    let popup = view
        .read_with(cx, |view, _| view.git_window())
        .expect("workspace popup");
    let mut popup_cx = VisualTestContext::from_window(popup.into(), &cx.cx);
    popup_cx.update(|window, _| window.activate_window());
    fit_popup_before_input(&mut popup_cx);
    click(&mut popup_cx, "workspace-New worktree".into());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.workspace().mode),
        WorkspaceMode::Worktree
    );
    served.proxy.hold_answers(false);
    cx.update(|window, cx| {
        window.activate_window();
        let focus = view.read(cx).prompt().focus_handle(cx);
        window.focus(&focus, cx);
    });
    cx.simulate_input("Keep this question");
    click(cx, "quick-project".into());
    assert_eq!(
        view.read_with(cx, |view, _| view.picker()),
        Some(minicode_native::quick_composer::Picker::Project)
    );
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("Enter"),
    });
    assert_eq!(view.read_with(cx, |view, _| view.picker()), None);
    assert_eq!(
        view.read_with(cx, |view, _| view.cwd().map(str::to_owned)),
        Some(ATLAS.into())
    );
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.workspace().mode,
            WorkspaceMode::Current,
            "an explicit project choice resets workspace selection even for the current project"
        );
        assert!(view.workspace().tree.is_none());
        assert!(view.workspace().base.is_none());
        assert_eq!(view.prompt().read(cx).text(), "Keep this question");
    });
    cx.simulate_input(" after picking");
    assert_eq!(prompt_text(&view, cx), "Keep this question after picking");
    assert_eq!(calls.borrow().dismissed, 0);
    assert!(served.creates().is_empty());
}
