use super::*;
use crate::settings::flow_tests::{Fixture, until};
use gpui::{FocusHandle, InteractiveElement, TestAppContext, VisualTestContext};

struct Host {
    page: Entity<WorktreesPage>,
    focus: FocusHandle,
}

#[gpui::test]
fn worktree_creation_time_is_on_the_right_and_unknown_times_have_no_placeholder(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let page = cx.new(|cx| WorktreesPage::new(fixture.machine.clone(), String::new(), true, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        Host {
            page: page.clone(),
            focus: cx.focus_handle(),
        }
    });
    cx.simulate_resize(gpui::size(px(1200.), px(1500.)));
    until(cx, "worktrees loaded", |cx| page.read(cx).data.is_some());
    page.update(cx, |page, cx| {
        page.data
            .as_mut()
            .expect("worktrees loaded")
            .worktrees
            .truncate(1);
        let tree = &mut page.data.as_mut().expect("worktrees loaded").worktrees[0];
        tree.is_main = false;
        tree.created_at = Some(jiff::Timestamp::now().as_millisecond() - 300_000);
        cx.notify();
    });
    minicode_launch::testing::render_frame(cx);
    let bounds = cx
        .debug_bounds("worktree-created-time")
        .expect("known creation time is rendered");
    assert!(
        bounds.origin.x > px(600.),
        "time belongs on the row's right"
    );
    page.update(cx, |page, cx| {
        page.data.as_mut().expect("worktrees loaded").worktrees[0].created_at = None;
        cx.notify();
    });
    minicode_launch::testing::render_frame(cx);
    assert!(
        cx.debug_bounds("worktree-created-time").is_none(),
        "unknown time has no placeholder"
    );
}

#[gpui::test]
fn an_archived_remote_project_can_be_picked_and_routes_worktrees_to_its_owner(
    cx: &mut TestAppContext,
) {
    use minicode_connection::minicode_protocol::sessions::{
        ProjectUpdateParams, ProjectsList, ProjectsListParams, ProjectsUpdate,
    };
    let fixture = Fixture::new(cx);
    let faults = fixture.faults();
    let project = faults
        .call::<ProjectsList>(ProjectsListParams { app: None })
        .remove(0);
    faults.call::<ProjectsUpdate>(ProjectUpdateParams {
        project_id: project.id,
        archived: Some(true),
        ..Default::default()
    });
    let remote = cx.update(|cx| fixture.machine.bridged("mock-remote", cx));
    let page = cx.new(|cx| WorktreesPage::new(fixture.machine.clone(), String::new(), true, cx));
    page.update(cx, |page, cx| {
        page.set_machines(vec![fixture.machine.clone(), remote.clone()], cx)
    });
    until(cx, "all machine project choices", |cx| {
        page.read(cx)
            .project_sources
            .keys()
            .any(|key| key.starts_with("remote://"))
    });
    let (key, cwd) = page.read_with(cx, |page, _| {
        page.project_sources
            .iter()
            .find(|(_, (machine, _))| machine.id == remote.id)
            .map(|(key, (_, cwd))| (key.clone(), cwd.clone()))
            .expect("remote project")
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        Host {
            page: page.clone(),
            focus: cx.focus_handle(),
        }
    });
    cx.simulate_a11y_activation();
    page.update_in(cx, |page, window, cx| {
        page.picker.update(cx, |picker, cx| picker.open(window, cx))
    });
    minicode_launch::testing::render_frame(cx);
    let archived_label = minicode_app_client::rules::paths::project_name(&project.cwd);
    assert!(
        cx.update(|window, _| minicode_ui::a11y::Tree::read(window)
            .expect("reader")
            .controls())
            .iter()
            .any(|control| control.role == "Button" && control.name == archived_label),
        "archived projects remain available in the worktree picker"
    );
    let label = minicode_app_client::rules::paths::project_name(&cwd);
    let rows = cx
        .update(|window, _| {
            minicode_ui::a11y::Tree::read(window)
                .expect("reader")
                .measurements()
        })
        .into_iter()
        .filter(|control| control.control.name == label && control.control.role == "Button")
        .collect::<Vec<_>>();
    assert!(!rows.is_empty(), "remote project is visible: {key}");
    let row = rows.last().expect("remote project row");
    cx.simulate_click(
        gpui::point(
            px((row.bounds[0] + row.bounds[2] / 2.) as f32),
            px((row.bounds[1] + row.bounds[3] / 2.) as f32),
        ),
        gpui::Modifiers::none(),
    );
    until(cx, "worktree request uses remote owner", |_| {
        fixture
            .calls("worktrees.project")
            .iter()
            .any(|call| call["env"] == "mock-remote" && call["params"]["cwd"] == cwd)
    });
    assert_eq!(
        page.read_with(cx, |page, _| page.machine.id.clone()),
        remote.id
    );
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(minicode_ui::focus::traverse)
            .child(self.page.clone())
    }
}

fn key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).expect("valid key"),
    });
    cx.run_until_parked();
}

fn reach(cx: &mut VisualTestContext, label: &str) {
    for _ in 0..20 {
        key(cx, "tab");
        minicode_launch::testing::render_frame(cx);
        if cx.update(|window, _| {
            minicode_ui::a11y::Tree::read(window)
                .and_then(|tree| tree.focused())
                .is_some_and(|control| control.name == label)
        }) {
            return;
        }
    }
    panic!("Tab must reach {label} in the worktree controls");
}

#[gpui::test]
fn keyboard_create_refresh_delete_and_cancel_reach_the_real_worktree_actions(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    cx.update(minicode_ui::field::bind_keys);
    let page = cx.new(|cx| WorktreesPage::new(fixture.machine.clone(), String::new(), true, cx));
    let (host, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        Host {
            page: page.clone(),
            focus: cx.focus_handle(),
        }
    });
    cx.simulate_resize(gpui::size(px(1200.), px(1500.)));
    cx.simulate_a11y_activation();
    until(cx, "worktrees loaded", |cx| page.read(cx).data.is_some());
    cx.update(|window, cx| host.read(cx).focus.clone().focus(window, cx));
    reach(cx, "Create worktree");
    key(cx, "enter");
    assert!(page.read_with(cx, |page, _| page.creating.is_some()));
    reach(cx, "Cancel");
    key(cx, "enter");
    assert!(page.read_with(cx, |page, _| page.creating.is_none()));
    cx.update(|window, cx| host.read(cx).focus.clone().focus(window, cx));
    let before = fixture.calls("worktrees.list").len();
    reach(cx, "Refresh worktrees");
    key(cx, "enter");
    until(cx, "refresh routed", |_| {
        fixture.calls("worktrees.list").len() > before
    });
    until(cx, "worktrees reloaded", |cx| page.read(cx).data.is_some());
    page.update(cx, |page, cx| {
        page.data
            .as_mut()
            .expect("loaded worktrees")
            .worktrees
            .push(Worktree {
                path: "/synthetic/keyboard-tree".into(),
                branch: Some("keyboard-tree".into()),
                head: "synthetic".into(),
                is_main: false,
                locked: false,
                prunable: false,
                missing: false,
                dirty: Some(false),
                unpushed: Some(0),
                landed: Some(true),
                created_at: None,
                session_ids: Vec::new(),
            });
        cx.notify();
    });
    cx.update(|window, cx| host.read(cx).focus.clone().focus(window, cx));
    reach(cx, "Delete keyboard-tree");
    key(cx, "enter");
    assert!(page.read_with(cx, |page, _| page.deleting.is_some()));
    reach(cx, "Cancel");
    key(cx, "enter");
    assert!(page.read_with(cx, |page, _| page.deleting.is_none()));
}
