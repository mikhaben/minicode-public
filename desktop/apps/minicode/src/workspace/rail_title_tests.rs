use super::*;

#[gpui::test]
fn renaming_a_session_from_the_rail_sweeps_its_new_title_in_and_then_draws_it_still(
    cx: &mut TestAppContext,
) {
    let (fixture, cx) = windowed(cx);
    let workspace = fixture.workspace().clone();
    let (id, key) = workspace.read_with(cx, |workspace, _| {
        workspace
            .rail_items
            .iter()
            .find_map(|item| match &item.item {
                crate::rail::Item::Session(card) if !card.needs_approval && !card.draft => {
                    Some((card.id.clone(), item.key.clone()))
                }
                _ => None,
            })
            .expect("a settled session row")
    });
    let morph: &'static str =
        Box::leak(format!("{}-title-morph", crate::rail::selector(&key)).into_boxed_str());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(morph).is_none(),
        "a row's first title draws still"
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.start_session_rename(&id, window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("Sparkling title");
    cx.simulate_keystrokes("enter");
    let renamed = |cx: &gpui::App| {
        workspace.read(cx).rail_items.iter().any(|item| {
            matches!(&item.item, crate::rail::Item::Session(card)
                if card.id == id && card.title.contains("Sparkling title"))
        })
    };
    until(cx, "the daemon's renamed title reaches the rail", renamed);
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(morph).is_some(),
        "the renamed title sweeps in"
    );
    cx.executor().advance_clock(minicode_ui::title_morph::LASTS);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(morph).is_none(),
        "the sweep ends and the new title draws still"
    );
}
