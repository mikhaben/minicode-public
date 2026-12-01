use std::cell::Cell;
use std::rc::Rc;

use gpui::TestAppContext;

#[gpui::test]
fn without_a_callback_every_quit_proceeds(cx: &mut TestAppContext) {
    assert!(cx.simulate_terminate_request());
}

#[gpui::test]
fn the_callback_decides_each_request_and_its_deferred_work_runs(cx: &mut TestAppContext) {
    let asked = Rc::new(Cell::new(0));
    let deferred = Rc::new(Cell::new(0));
    let (counted, flushed) = (asked.clone(), deferred.clone());
    cx.update(|cx| {
        cx.on_should_terminate(move |cx| {
            counted.set(counted.get() + 1);
            let flushed = flushed.clone();
            cx.defer(move |_| flushed.set(flushed.get() + 1));
            false
        })
    });

    assert!(!cx.simulate_terminate_request(), "false cancels the quit");
    assert!(
        !cx.simulate_terminate_request(),
        "the callback stays registered"
    );
    assert_eq!(asked.get(), 2);
    assert_eq!(
        deferred.get(),
        2,
        "work the callback defers runs before the request returns"
    );

    cx.update(|cx| cx.on_should_terminate(|_| true));
    assert!(
        cx.simulate_terminate_request(),
        "a later callback replaces the first"
    );
    assert_eq!(asked.get(), 2);
}

#[gpui::test]
fn a_request_while_the_app_is_updating_is_cancelled_without_running_the_callback(
    cx: &mut TestAppContext,
) {
    let asked = Rc::new(Cell::new(0));
    let counted = asked.clone();
    cx.update(|cx| {
        cx.on_should_terminate(move |_| {
            counted.set(counted.get() + 1);
            true
        })
    });
    let probe = cx.clone();

    let answered = cx.update(|_| probe.simulate_terminate_request());
    assert!(
        !answered,
        "a reentrant request cancels instead of panicking"
    );
    assert_eq!(asked.get(), 0);
    assert!(cx.simulate_terminate_request());
    assert_eq!(asked.get(), 1);
}
