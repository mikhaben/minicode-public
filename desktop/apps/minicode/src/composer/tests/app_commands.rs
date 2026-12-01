use super::*;

#[gpui::test]
fn a_typed_compact_runs_on_the_first_enter_instead_of_completing_the_menu(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    follow(
        &host,
        false,
        serde_json::json!({ "model": "claude:opus-5-5" }),
        cx,
    );
    super::undo_lock::models_ready(&host, cx);
    cx.simulate_input("/compact");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let composer = composer(&host, cx);
    assert_eq!(draft(&host, cx).map(|draft| draft.text), None);
    let notice = composer.read_with(cx, |composer, _| composer.file_notice().map(str::to_owned));
    assert!(
        notice.is_some_and(|notice| notice.starts_with("Compacting failed")),
        "the unconnected machine refused the compact it was sent"
    );
}

#[gpui::test]
fn tab_still_completes_a_partial_compact_command(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    follow(&host, false, serde_json::json!({}), cx);
    cx.simulate_input("/comp");
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(
        draft(&host, cx).map(|draft| draft.text),
        Some("/compact ".into())
    );
}
