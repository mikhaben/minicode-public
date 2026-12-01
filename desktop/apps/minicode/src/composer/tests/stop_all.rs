use super::*;

fn located_ids(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        minicode_ui::locator::start_locating(cx);
        minicode_ui::locator::begin_frame(cx);
        window.refresh();
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        minicode_ui::locator::located(cx)
            .iter()
            .filter_map(|control| control.id.as_ref().map(|id| id.to_string()))
            .collect()
    })
}

fn press(id: &str, cx: &mut VisualTestContext) {
    located_ids(cx);
    cx.update(|window, cx| {
        let located = minicode_ui::locator::located(cx).to_vec();
        let control =
            minicode_ui::locator::find(&located, &minicode_ui::locator::Find::Id(id.into()), None)
                .unwrap_or_else(|| panic!("{id} is drawn"))
                .clone();
        minicode_ui::locator::press(&control, window, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn after_a_double_escape_stops_a_turn_the_next_one_asks_before_stopping_its_background_work(
    cx: &mut TestAppContext,
) {
    let (host, cx) = open(None, cx);
    let work = serde_json::json!({ "backgroundTasks": ["pnpm dev"] });
    follow(&host, true, work.clone(), cx);
    cx.simulate_keystrokes("escape escape");
    assert_eq!(events(&host, cx), [ComposerEvent::Stop]);
    follow(&host, false, work, cx);
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("composer-stop-armed").is_some());
    assert!(cx.debug_bounds("stop-all-modal").is_none());
    cx.simulate_keystrokes("escape");
    assert!(
        cx.debug_bounds("stop-all-modal").is_some(),
        "the second Escape asks"
    );
    assert_eq!(events(&host, cx), [ComposerEvent::Stop]);
    cx.simulate_keystrokes("escape");
    assert!(
        cx.debug_bounds("stop-all-modal").is_none(),
        "Escape cancels the ask"
    );
    assert!(cx.debug_bounds("composer-stop-armed").is_none());
    assert_eq!(events(&host, cx), [ComposerEvent::Stop]);
    cx.simulate_keystrokes("escape escape");
    assert!(cx.debug_bounds("stop-all-modal").is_some(), "it asks again");
}

#[gpui::test]
fn opencodes_background_work_gets_only_an_ok_since_opencode_cannot_stop_it(
    cx: &mut TestAppContext,
) {
    let (host, cx) = open(None, cx);
    follow(
        &host,
        false,
        serde_json::json!({ "harness": "opencode", "backgroundTasks": ["pnpm dev"] }),
        cx,
    );
    let stop = cx
        .debug_bounds("composer-stop")
        .expect("OpenCode's Stop")
        .center();
    cx.simulate_click(stop, gpui::Modifiers::none());
    assert!(cx.debug_bounds("stop-all-modal").is_some());
    let ids = located_ids(cx);
    assert!(ids.iter().any(|id| id == "stop-all-ok"), "{ids:?}");
    assert!(!ids.iter().any(|id| id == "stop-all-confirm"), "{ids:?}");
    press("stop-all-ok", cx);
    assert!(cx.debug_bounds("stop-all-modal").is_none());
    assert_eq!(events(&host, cx), []);
}
