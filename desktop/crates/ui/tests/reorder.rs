use std::time::Duration;

use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    TestAppContext, VisualTestContext, Window, div, px,
};
use minicode_ui::reorder::{REORDER, REORDER_EASE, ReorderMotion};

const ROW: f32 = 20.;

struct Host {
    ids: Vec<String>,
    motion: ReorderMotion,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.motion.order(&self.ids);
        let rows = self.ids.iter().map(|id| {
            let selector = format!("row-{id}");
            self.motion.row(
                id.clone(),
                div()
                    .h(px(ROW))
                    .debug_selector(move || selector.clone())
                    .child(id.clone()),
            )
        });
        div()
            .pt(px(40.))
            .child(self.motion.list(div().flex().flex_col().children(rows)))
    }
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    names: &[&str],
) -> (Entity<Host>, &'a mut VisualTestContext) {
    let (host, cx) = cx.add_window_view(|_, _| Host {
        ids: ids(names),
        motion: ReorderMotion::default(),
    });
    cx.run_until_parked();
    (host, cx)
}

fn show(cx: &mut VisualTestContext, host: &Entity<Host>, names: &[&str]) {
    host.update(cx, |host, cx| {
        host.ids = ids(names);
        cx.notify();
    });
    cx.run_until_parked();
}

fn top(cx: &mut VisualTestContext, id: &str) -> f32 {
    let selector: &'static str = Box::leak(format!("row-{id}").into_boxed_str());
    f32::from(cx.debug_bounds(selector).expect("the row is drawn").top())
}

fn redraw_at(cx: &mut VisualTestContext, host: &Entity<Host>, elapsed: Duration) {
    cx.executor().advance_clock(elapsed);
    host.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

#[gpui::test]
fn swapped_rows_start_where_they_were_and_ease_into_their_new_places(cx: &mut TestAppContext) {
    let (host, cx) = open(cx, &["a", "b", "c"]);
    let (a, b) = (top(cx, "a"), top(cx, "b"));
    show(cx, &host, &["b", "a", "c"]);
    assert_eq!(
        top(cx, "b"),
        b,
        "the row moving up is still drawn at its old place"
    );
    assert_eq!(top(cx, "a"), a);

    let half = REORDER / 2;
    redraw_at(cx, &host, half);
    let travelled = REORDER_EASE.at(0.5) * ROW;
    assert!(
        (top(cx, "b") - (b - travelled)).abs() <= 1.,
        "{}",
        top(cx, "b")
    );
    assert!(
        (top(cx, "a") - (a + travelled)).abs() <= 1.,
        "{}",
        top(cx, "a")
    );

    redraw_at(cx, &host, REORDER - half);
    assert_eq!((top(cx, "b"), top(cx, "a")), (a, b), "both land exactly");
}

#[gpui::test]
fn a_row_joining_the_list_moves_nothing(cx: &mut TestAppContext) {
    let (host, cx) = open(cx, &["a", "b"]);
    let first = top(cx, "a");
    show(cx, &host, &["c", "a", "b"]);
    assert_eq!(
        top(cx, "a"),
        first + ROW,
        "a membership change is not a reorder"
    );
}

#[gpui::test]
fn reduced_motion_puts_reordered_rows_in_place_at_once(cx: &mut TestAppContext) {
    let (host, cx) = open(cx, &["a", "b"]);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let first = top(cx, "a");
    show(cx, &host, &["b", "a"]);
    assert_eq!((top(cx, "b"), top(cx, "a")), (first, first + ROW));
}
