use gpui::{KeyUpEvent, Keystroke, Modifiers, PlatformTextSystem, TestDispatcher, point, px};
use minicode_app_client::rules::inbox_start::linked_work_item;
use minicode_app_client::rules::session_list::RowIndicatorKind;
use minicode_connection::minicode_protocol::inbox::InboxKind;
use minicode_ui::a11y::Tree;
use minicode_ui::locator::{Find, find, located, start_locating};

use super::journeys::{demo_flow, shown_ids};
use super::*;
use crate::support::mock_fault::{FaultControl, wire_error};

fn frame(flow: &mut Flow) {
    flow.cx.update(|window, cx| {
        minicode_ui::locator::begin_frame(cx);
        window.refresh();
        window.simulate_next_frame(cx);
    });
    flow.cx.run_until_parked();
}

fn age_glyphs(flow: &mut Flow, selector: &'static str) -> usize {
    let bounds = flow
        .cx
        .debug_bounds(selector)
        .expect("the age slot is drawn");
    flow.cx.update(|window, _| {
        window
            .painted_glyph_bounds()
            .iter()
            .filter(|glyph| {
                let center = glyph.center();
                let scale = window.scale_factor();
                bounds.contains(&point(px(center.x.0 / scale), px(center.y.0 / scale)))
            })
            .count()
    })
}

fn inter_context() -> TestAppContext {
    let text = gpui_apple::AppleTextSystem::new();
    text.add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/ui/tests/fixtures/inter-latin-opsz-normal.ttf"
    )))])
    .expect("the rendered row uses the shared Inter test font");
    TestAppContext::build_with_text_system(TestDispatcher::new(0), None, Arc::new(text))
}

fn idle_rows(flow: &mut Flow) -> Vec<(String, String, bool)> {
    flow.workspace.read_with(flow.cx, |workspace, _| {
        workspace
            .rail_items
            .iter()
            .filter_map(|item| match &item.item {
                Item::Session(card) if card.indicator.kind == RowIndicatorKind::Time => Some((
                    rail::selector(&item.key),
                    card.id.clone(),
                    card.linked.is_some() || card.branch.is_some() || card.automation,
                )),
                _ => None,
            })
            .collect()
    })
}

fn drawn_archive(flow: &mut Flow, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    flow.cx.read(|cx| {
        find(located(cx), &Find::Id(format!("{selector}-archive")), None).map(|found| found.bounds)
    })
}

#[test]
fn every_archive_button_centers_on_its_rows_title_line() {
    let mut context = inter_context();
    let cx = &mut context;
    let Some((mut flow, _server, _runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let workspace = flow.workspace.clone();
    flow.cx.update(move |window, cx| {
        let machine = workspace.read(cx).machine.clone();
        window.replace_root(cx, move |_, cx| {
            crate::offline::Shell::new(machine, workspace, cx)
        });
    });
    flow.cx.update(|_, cx| start_locating(cx));
    flow.first_idle();
    frame(&mut flow);
    let linked_row = idle_rows(&mut flow)
        .into_iter()
        .find(|(selector, id, _)| {
            unscoped(id).0.is_none() && drawn_archive(&mut flow, selector).is_some()
        })
        .map(|(_, id, _)| id)
        .expect("the demo rail draws a local idle row");
    let item = super::inbox_activity::snapshot_item(&mut flow, InboxKind::Pr);
    let linked = linked_work_item(&item).expect("a GitHub PR links");
    flow.workspace.update(flow.cx, |workspace, cx| {
        workspace.set_linked_work_item(&linked_row, Some(linked), cx)
    });
    flow.until("the linked row grows its second line", |workspace, _| {
        workspace
            .rail_items
            .iter()
            .any(|item| matches!(&item.item, Item::Session(card) if card.id == linked_row && card.linked.is_some()))
            .then_some(())
    });
    frame(&mut flow);
    let mut measured = Vec::new();
    let mut misaligned = Vec::new();
    for (selector, _, footer) in idle_rows(&mut flow) {
        let Some(button) = drawn_archive(&mut flow, &selector) else {
            continue;
        };
        let title_selector: &'static str = format!("{selector}-title").leak();
        let title = flow
            .cx
            .debug_bounds(title_selector)
            .unwrap_or_else(|| panic!("{selector} draws its title"));
        let offset = button.center().y - title.center().y;
        if offset.abs() > px(0.5) {
            misaligned.push(format!(
                "{selector}: Archive centre {:?}, title centre {:?}, off by {offset:?}",
                button.center().y,
                title.center().y
            ));
        }
        measured.push(footer);
    }
    assert!(
        misaligned.is_empty(),
        "Archive must sit on its row title's vertical centre:\n{}",
        misaligned.join("\n")
    );
    assert!(
        measured.iter().filter(|footer| !**footer).count() > 1 && measured.contains(&true),
        "idle rows with and without a second line are measured, second lines: {measured:?}"
    );
}

#[test]
fn an_idle_rows_age_yields_to_archive_on_hover_and_keyboard_focus_without_opening_it() {
    let mut context = inter_context();
    let cx = &mut context;
    let Some((mut flow, server, runtime)) = demo_flow(cx, "demo") else {
        return;
    };
    let workspace = flow.workspace.clone();
    flow.cx.update(move |window, cx| {
        let machine = workspace.read(cx).machine.clone();
        window.replace_root(cx, move |_, cx| {
            crate::offline::Shell::new(machine, workspace, cx)
        });
    });
    flow.cx.update(|_, cx| start_locating(cx));
    let active = flow.first_idle();
    flow.open(&active);
    let (id, title, key, row_label) = flow.until("another idle row is drawn", |workspace, _| {
        workspace
            .rail_items
            .iter()
            .find_map(|item| match &item.item {
                Item::Session(card)
                    if card.id != active
                        && card.indicator.kind == RowIndicatorKind::Time
                        && unscoped(&card.id).0.is_none() =>
                {
                    Some((
                        card.id.clone(),
                        card.title.clone(),
                        item.key.clone(),
                        card.label.clone(),
                    ))
                }
                _ => None,
            })
    });
    flow.workspace.update(flow.cx, |workspace, cx| {
        workspace.reveal(&id);
        cx.notify();
    });
    frame(&mut flow);
    let label = format!("Archive {title}");
    let button = flow.cx.read(|cx| {
        find(located(cx), &Find::Label(label.clone()), None)
            .expect("the idle row has an Archive button")
            .bounds
    });
    flow.workspace.read_with(flow.cx, |workspace, cx| {
        for item in &workspace.rail_items {
            if let Item::Session(card) = &item.item
                && card.indicator.kind != RowIndicatorKind::Time
            {
                assert!(
                    find(
                        located(cx),
                        &Find::Id(format!("{}-archive", rail::selector(&item.key))),
                        None
                    )
                    .is_none(),
                    "a status row keeps its status instead of Archive"
                );
            }
        }
    });
    let age: &'static str = format!("{}-age", rail::selector(&key)).leak();
    flow.cx
        .simulate_mouse_move(point(px(0.), px(0.)), None, Modifiers::none());
    frame(&mut flow);
    assert!(
        age_glyphs(&mut flow, age) > 1,
        "the resting row shows its age"
    );
    flow.cx
        .simulate_mouse_move(button.center(), None, Modifiers::none());
    frame(&mut flow);
    assert_eq!(
        age_glyphs(&mut flow, age),
        0,
        "hover replaces the age with Archive"
    );
    assert!(
        flow.cx.update(|window, cx| {
            let fill = minicode_ui::theme(cx).fill_control;
            window.painted_quads().iter().any(|quad| {
                let center = quad.bounds.center();
                let scale = window.scale_factor();
                quad.background.as_solid() == Some(fill)
                    && button.contains(&point(px(center.x.0 / scale), px(center.y.0 / scale)))
            })
        }),
        "the hovered Archive control paints its background"
    );
    flow.cx
        .simulate_mouse_move(point(px(0.), px(0.)), None, Modifiers::none());
    frame(&mut flow);
    flow.cx.simulate_a11y_activation();
    frame(&mut flow);
    let stops = flow.cx.update(|window, _| {
        Tree::read(window)
            .expect("accessible rail")
            .tab_stop_count()
    });
    let mut reached = false;
    for _ in 0..=stops {
        flow.cx.simulate_keystrokes("tab");
        frame(&mut flow);
        if flow
            .cx
            .update(|window, _| Tree::read(window).and_then(|tree| tree.focused()))
            .is_some_and(|control| control.name == row_label)
        {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab reaches the session row");
    assert_eq!(age_glyphs(&mut flow, age), 0, "row focus reveals Archive");
    flow.cx.simulate_keystrokes("tab");
    frame(&mut flow);
    assert_eq!(
        flow.cx
            .update(|window, _| Tree::read(window).and_then(|tree| tree.focused()))
            .map(|control| control.name),
        Some(label)
    );
    assert!(
        flow.cx.update(|window, cx| {
            let ink = minicode_ui::theme(cx).accent.opacity(0.5);
            window.painted_quads().iter().any(|quad| {
                let center = quad.bounds.center();
                let scale = window.scale_factor();
                quad.border_color == ink
                    && quad.border_widths.top.0 == scale
                    && button.contains(&point(px(center.x.0 / scale), px(center.y.0 / scale)))
            })
        }),
        "the keyboard-focused Archive control paints its focus ring"
    );
    let faults = FaultControl::open(runtime.handle(), &server);
    faults.send(serde_json::json!({
        "action": "fail", "method": "sessions.update", "match": {"sessionId": id},
        "error": wire_error("conflict", "Archive refused by the machine")
    }));
    flow.cx.simulate_keystrokes("enter");
    flow.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").expect("Enter"),
    });
    let started = Instant::now();
    while !flow.cx.has_pending_prompt() {
        assert!(started.elapsed() < WAIT, "archive refusal is reported");
        flow.cx.run_until_parked();
        std::thread::sleep(POLL);
    }
    assert!(
        flow.workspace
            .read_with(flow.cx, |workspace, _| shown_ids(workspace).contains(&id))
    );
    flow.cx.simulate_prompt_answer("OK");
    frame(&mut flow);
    let button = flow.cx.read(|cx| {
        find(located(cx), &Find::Label(format!("Archive {title}")), None)
            .expect("refused Archive remains available")
            .bounds
    });
    flow.cx
        .simulate_mouse_move(button.center(), None, Modifiers::none());
    flow.cx.simulate_click(button.center(), Modifiers::none());
    flow.until_sent_with(
        "\"sessions.update\"",
        &[&format!("\"sessionId\":\"{id}\""), "\"archived\":true"],
    );
    flow.until("the archived row leaves the navigator", |workspace, _| {
        (!shown_ids(workspace).contains(&id)).then_some(())
    });
    assert_eq!(
        flow.workspace.read_with(flow.cx, |workspace, _| workspace
            .decks
            .active_session()
            .map(str::to_owned)),
        Some(active)
    );
    assert!(
        !flow
            .workspace
            .read_with(flow.cx, |workspace, _| workspace.views.contains_key(&id)),
        "Archive never opens or prefetches the row"
    );
}
