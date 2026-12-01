use super::*;
use crate::settings::flow_tests::{Fixture, until};
use gpui::TestAppContext;
use minicode_connection::machines::{MachineId, Machines};

struct Host(Entity<NewChats>);

#[gpui::test]
fn new_chat_access_uses_the_rich_picker_and_saves_the_clicked_mode(cx: &mut TestAppContext) {
    use crate::settings::view::control_tests::click;
    let fixture = Fixture::new(cx);
    let data = cx.new(|cx| Data::new(fixture.machine.clone(), cx));
    let page = cx.new(|cx| NewChats::new(data.clone(), cx));
    until(cx, "settings loaded", |cx| {
        data.read(cx).loaded && page.read(cx).catalog.is_some()
    });
    data.update(cx, |data, cx| {
        data.set(
            SettingChange::ModelsDefaults(ModelDefaults {
                runtime_mode: Some(RuntimeMode::FullAccess),
                ..Default::default()
            }),
            cx,
        )
    });
    until(cx, "fixed access saved", |cx| {
        !data.read(cx).pending.contains("models.defaults")
    });
    let (_, cx) = cx.add_window_view(|window, _| {
        window.activate_window();
        Host(page.clone())
    });
    cx.simulate_a11y_activation();
    click(cx, "Full access");
    assert!(cx.debug_bounds("access-picker-menu").is_some());
    click(cx, "Supervised");
    until(cx, "access saved", |cx| {
        data.read(cx).values().daemon.models_defaults.runtime_mode == Some(RuntimeMode::Supervised)
    });
}
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

#[gpui::test]
fn failed_model_catalogs_do_not_hide_independent_session_settings(cx: &mut TestAppContext) {
    use crate::settings::view::control_tests::press;
    let fixture = Fixture::new(cx);
    fixture.faults().send(serde_json::json!({
        "action": "fail",
        "method": "models.list",
        "times": HARNESSES.len(),
        "error": crate::support::mock_fault::wire_error("unavailable", "Synthetic catalog failure")
    }));
    cx.update(minicode_ui::locator::start_locating);
    let data = cx.new(|cx| Data::new(fixture.machine.clone(), cx));
    let page = cx.new(|cx| NewChats::new(data.clone(), cx));
    until(cx, "settings loaded and model catalogs refused", |cx| {
        data.read(cx).loaded
            && !page.read(cx).reading
            && page.read(cx).catalog.is_none()
            && page.read(cx).catalog_error.is_some()
    });
    let (_, cx) = cx.add_window_view(|window, _| {
        window.activate_window();
        Host(page.clone())
    });
    let before = data.read_with(cx, |data, _| data.values().daemon.sessions_idle_compaction);
    press(cx, "idle-compaction");
    assert_eq!(
        data.read_with(cx, |data, _| data.values().daemon.sessions_idle_compaction),
        !before,
        "the click edits the independent setting before waiting for its wire result"
    );
    until(cx, "idle setting saved despite catalog failure", |cx| {
        fixture
            .calls("settings.set")
            .iter()
            .any(|call| call["params"]["key"] == "sessions.idleCompaction")
            && !data.read(cx).pending.contains("sessions.idleCompaction")
    });
    assert!(page.read_with(cx, |page, _| page.catalog.is_none()
        && page.catalog_error.is_some()));
    assert!(cx.debug_bounds("auto-archive-trigger").is_some());
}

#[gpui::test]
fn access_only_defaults_are_fixed_even_without_an_explicit_harness(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let data = cx.new(|cx| Data::new(fixture.machine.clone(), cx));
    let page = cx.new(|cx| NewChats::new(data.clone(), cx));
    until(cx, "settings and catalog load", |cx| {
        data.read(cx).loaded && page.read(cx).catalog.is_some() && !page.read(cx).reading
    });
    data.update(cx, |data, cx| {
        data.set(
            SettingChange::ModelsDefaults(ModelDefaults {
                runtime_mode: Some(RuntimeMode::FullAccess),
                ..Default::default()
            }),
            cx,
        );
    });
    until(cx, "access-only defaults saved", |cx| {
        !data.read(cx).pending.contains("models.defaults")
    });
    let (_, cx) = cx.add_window_view(|_, _| Host(page));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("new-chat-model").is_some(),
        "fixed access must not hide the model row behind Reuse last used"
    );
}

#[gpui::test]
fn unread_settings_do_not_draw_editable_defaults_and_offline_cached_settings_still_draw(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().expect("isolated preferences");
    cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
    let runtime = minicode_connection::runtime().expect("synthetic runtime");
    let machines =
        cx.new(|_| Machines::new(runtime.handle().clone(), crate::app::client_options()));
    let data = cx.new(|cx| {
        Data::new(
            crate::machine::Machine {
                machines,
                id: MachineId::local(),
            },
            cx,
        )
    });
    let page = cx.new(|cx| NewChats::new(data.clone(), cx));
    page.update(cx, |page, _| {
        page.catalog = Some(HostModelCatalog::default());
        page.reading = false;
    });
    let (_, cx) = cx.add_window_view(|_, _| Host(page));
    cx.run_until_parked();
    assert!(cx.debug_bounds("reuse-last-used").is_none());
    data.update(cx, |data, cx| {
        data.loaded = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("reuse-last-used").is_some());
    assert!(cx.debug_bounds("auto-archive-trigger").is_some());
}

fn click_through(visual: &mut gpui::VisualTestContext, ids: &[&'static str]) {
    for id in ids {
        let bounds = visual
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("visible model control {id}"));
        visual.simulate_click(bounds.center(), gpui::Modifiers::none());
        visual.run_until_parked();
    }
}

fn settled(cx: &mut TestAppContext) -> (Fixture, Entity<Data>, Entity<NewChats>) {
    let fixture = Fixture::new(cx);
    let data = cx.new(|cx| Data::new(fixture.machine.clone(), cx));
    let page = cx.new(|cx| NewChats::new(data.clone(), cx));
    until(cx, "settings and catalog load", |cx| {
        data.read(cx).loaded && page.read(cx).catalog.is_some() && !page.read(cx).reading
    });
    (fixture, data, page)
}

#[gpui::test]
fn the_new_chat_model_uses_the_composers_picker_and_saves_a_model_from_another_provider(
    cx: &mut TestAppContext,
) {
    let (fixture, data, page) = settled(cx);
    let second = cx.new(|cx| NewChats::new(data.clone(), cx));
    until(cx, "second page reads", |cx| !second.read(cx).reading);
    let calls: Vec<_> = fixture
        .calls("models.list")
        .into_iter()
        .filter(|call| call["params"]["projectId"].is_null())
        .collect();
    assert_eq!(calls.len(), HARNESSES.len(), "one shared read per harness");
    let (first, next) = page.read_with(cx, |page, _| {
        let offered = page.offered();
        let first = offered.first().expect("fixture model").clone();
        let next = offered
            .iter()
            .find(|model| model.harness == HarnessId::new("codex"))
            .expect("second provider")
            .clone();
        (first, next)
    });
    page.update(cx, |page, cx| {
        page.fix(
            first.harness,
            first.id,
            BTreeMap::new(),
            RuntimeMode::Supervised,
            cx,
        )
    });
    until(cx, "fixed defaults saved", |cx| {
        !data.read(cx).pending.contains("models.defaults")
    });
    let (_, visual) = cx.add_window_view(|_, _| Host(page.clone()));
    visual.run_until_parked();
    let row: &'static str = format!("model-row-{}", next.id).leak();
    click_through(
        visual,
        &[
            "new-chat-model",
            "new-chat-card-model",
            "model-tab-codex",
            row,
        ],
    );
    until(cx, "model selection saved", |cx| {
        !data.read(cx).pending.contains("models.defaults")
    });
    data.read_with(cx, |data, _| {
        assert!(data.error.is_none(), "{:?}", data.error);
        let defaults = data.values().daemon.models_defaults;
        assert_eq!(defaults.default_harness, Some(next.harness));
        assert_eq!(defaults.default_models.get(&next.harness), Some(&next.id));
    });
}

#[gpui::test]
fn fallback_chips_open_their_own_picker_remove_from_the_chain_and_reorder_by_drag(
    cx: &mut TestAppContext,
) {
    let (_fixture, data, page) = settled(cx);
    let chain: Vec<FallbackModel> = page.read_with(cx, |page, _| {
        page.offered()
            .into_iter()
            .take(3)
            .map(|model| FallbackModel {
                harness: model.harness,
                model: model.id,
                model_settings: BTreeMap::new(),
            })
            .collect()
    });
    assert_eq!(chain.len(), 3, "the fixture offers three models");
    page.update(cx, |page, cx| {
        page.set(SettingChange::ModelsFallbacks(chain.clone()), cx)
    });
    until(cx, "fallbacks saved", |cx| {
        !data.read(cx).pending.contains("models.fallbacks")
    });
    let saved = |cx: &mut gpui::VisualTestContext| {
        data.read_with(cx, |data, _| data.values().daemon.models_fallbacks)
    };
    let (_, visual) = cx.add_window_view(|_, _| Host(page.clone()));
    visual.run_until_parked();
    assert!(visual.debug_bounds("fallback-1-model-card").is_none());
    click_through(visual, &["fallback-1-model"]);
    assert!(
        visual.debug_bounds("fallback-1-model-card").is_some(),
        "the whole chip opens that fallback's picker"
    );
    assert!(visual.debug_bounds("fallback-0-model-card").is_none());
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();

    let first = visual.debug_bounds("fallback-0-model").expect("first chip");
    let last = visual.debug_bounds("fallback-2-model").expect("last chip");
    visual.simulate_mouse_down(
        first.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    visual.run_until_parked();
    let past = gpui::point(last.right() - gpui::px(2.), last.center().y);
    for step in 1..=8 {
        let x = first.center().x + (past.x - first.center().x) * (step as f32 / 8.);
        visual.simulate_mouse_move(
            gpui::point(x, past.y),
            Some(gpui::MouseButton::Left),
            gpui::Modifiers::none(),
        );
        visual.run_until_parked();
    }
    visual.simulate_mouse_up(past, gpui::MouseButton::Left, gpui::Modifiers::none());
    visual.run_until_parked();
    until(visual, "reorder saved", |cx| {
        !data.read(cx).pending.contains("models.fallbacks")
    });
    assert_eq!(
        saved(visual),
        vec![chain[1].clone(), chain[2].clone(), chain[0].clone()],
        "dragging the first chip past the last moves it to the end"
    );
    assert!(
        visual.debug_bounds("fallback-0-model-card").is_none()
            && visual.debug_bounds("fallback-2-model-card").is_none(),
        "a drag does not also open a picker"
    );

    let chip = visual.debug_bounds("fallback-0-model").expect("chip");
    visual.simulate_mouse_move(chip.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    crate::settings::view::control_tests::press(visual, "fallback-0-remove");
    until(visual, "removal saved", |cx| {
        !data.read(cx).pending.contains("models.fallbacks")
    });
    assert_eq!(saved(visual), vec![chain[2].clone(), chain[0].clone()]);
    assert!(
        visual.debug_bounds("fallback-0-model-card").is_none(),
        "removing does not open the chip's picker"
    );
}
