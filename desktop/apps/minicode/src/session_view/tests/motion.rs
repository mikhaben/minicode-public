use super::*;
use std::time::Duration;

#[gpui::test]
fn the_first_send_moves_the_session_composer_from_the_empty_slot_to_its_dock(
    cx: &mut gpui::TestAppContext,
) {
    let opened = opened(cx);
    opened
        .view
        .update(opened.cx, |view, cx| view.step(snapshot(json!([])), cx));
    opened.cx.update(|window, _| window.refresh());
    opened.cx.run_until_parked();
    let bounds = |opened: &mut Opened| {
        opened.view.read_with(opened.cx, |view, cx| {
            view.composer
                .read(cx)
                .layout_bounds()
                .expect("composer bounds")
        })
    };
    let mut opened = opened;
    let from = bounds(&mut opened);
    opened.view.update(opened.cx, |view, cx| {
        view.undo_send = false;
        view.send("First turn".to_owned(), false, Vec::new(), None, cx);
        view.step(
            snapshot(json!([{ "id": "first", "role": "user", "text": "First turn" }])),
            cx,
        );
    });
    opened.cx.update(|window, _| window.refresh());
    opened.cx.run_until_parked();
    let start = bounds(&mut opened);
    assert_eq!(start.top(), from.top());
    assert_eq!(start.center().x, from.center().x);
    opened
        .cx
        .executor()
        .advance_clock(Duration::from_millis(120));
    opened.cx.update(|window, _| window.refresh());
    opened.cx.run_until_parked();
    let middle = bounds(&mut opened);
    assert!(middle.top() > start.top(), "{start:?} -> {middle:?}");
    opened
        .cx
        .executor()
        .advance_clock(Duration::from_millis(360));
    opened.cx.update(|window, _| window.refresh());
    opened.cx.run_until_parked();
    assert!(bounds(&mut opened).top() > middle.top());
}
