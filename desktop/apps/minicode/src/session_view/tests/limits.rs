use super::*;

fn limited(resets_at: i64) -> Result<Step<SessionTopic>, CommandError> {
    limited_by(json!({ "resetsAt": resets_at }))
}

fn limited_by(usage_limit: serde_json::Value) -> Result<Step<SessionTopic>, CommandError> {
    limited_turn(usage_limit, json!([]))
}

fn limited_turn(
    usage_limit: serde_json::Value,
    tail: serde_json::Value,
) -> Result<Step<SessionTopic>, CommandError> {
    let mut blocks = vec![json!({ "id": "u", "role": "user", "text": "Go" })];
    blocks.extend(
        tail.as_array()
            .expect("synthetic turn blocks")
            .iter()
            .cloned(),
    );
    Ok(Step::Snapshot {
        data: serde_json::from_value(json!({ "kind": "snapshot", "value": {
            "projectId": "p", "app": "minicode", "revision": 1, "status": "idle",
            "createdAt": 0, "updatedAt": 0,
            "session": {
                "id": "s-1", "harness": "claude", "model": "", "modelSettings": {},
                "runtimeMode": "supervised", "title": "S", "cwd": "/work/atlas",
                "blocks": blocks,
                "usageLimit": usage_limit
            }
        }}))
        .expect("a limited session"),
        cursor: "c1".into(),
    })
}

fn identify_machine(composer: &Entity<Composer>, cx: &mut App) {
    composer.update(cx, |composer, cx| {
        composer.set_machines(
            vec![crate::composer::ChoiceMachine {
                environment_id: "atlas".into(),
                name: "Atlas Studio".into(),
                local: false,
                icon: None,
                state: minicode_app_client::rules::machine_status::ConnectionState::Connected,
                line: None,
            }],
            cx,
        );
    });
}

fn error(opened: &mut Opened) -> Option<String> {
    opened
        .view
        .read_with(opened.cx, |view, _| view.error().map(str::to_owned))
}

#[gpui::test]
fn an_observed_future_reset_offers_only_dismiss(cx: &mut gpui::TestAppContext) {
    let mut opened = opened(cx);
    opened.view.update(opened.cx, |view, cx| {
        view.step(limited(i64::MAX / 2), cx);
    });
    assert!(opened.cx.debug_bounds("usage-limit").is_some());
    assert!(opened.cx.debug_bounds("usage-limit-resume").is_none());
    assert!(
        opened
            .cx
            .debug_bounds("usage-limit-resume-at-reset")
            .is_none()
    );
    click(opened.cx, "usage-limit-dismiss");
    assert!(error(&mut opened).is_some_and(|e| e.starts_with("Updating the usage limit failed")));
}

#[gpui::test]
fn refused_or_unknown_usage_offers_manual_resume_without_provider_actions(
    cx: &mut gpui::TestAppContext,
) {
    let opened = opened(cx);
    for limit in [json!({}), json!({"accountBlock":"creditsExhausted"})] {
        opened
            .view
            .update(opened.cx, |view, cx| view.step(limited_by(limit), cx));
        opened.cx.update(|window, _| window.refresh());
        opened.cx.run_until_parked();
        assert!(opened.cx.debug_bounds("usage-limit-resume").is_some());
        assert!(opened.cx.debug_bounds("usage-limit-dismiss").is_some());
        assert!(
            opened
                .cx
                .debug_bounds("usage-limit-account-action")
                .is_none()
        );
        assert!(
            opened
                .cx
                .debug_bounds("usage-limit-resume-at-reset")
                .is_none()
        );
    }
}

#[gpui::test]
fn an_authentication_refusal_names_the_cli_and_the_selected_machine(cx: &mut gpui::TestAppContext) {
    let opened = opened(cx);
    opened.view.update(opened.cx, |view, cx| {
        identify_machine(view.composer(), cx);
        view.step(limited_turn(serde_json::Value::Null, json!([
            {"id":"auth","role":"system","text":"Provider refused the request","notice":"error","authRequired":true}
        ])), cx);
        let notice = view.cli_sign_in_notice(cx).expect("CLI recovery");
        assert_eq!(notice.text, "Sign in with the Claude Code CLI on Atlas Studio.");
        assert!(notice.actions.is_empty());
    });
    opened.cx.update(|window, _| window.refresh());
    opened.cx.run_until_parked();
    assert!(opened.cx.debug_bounds("provider-cli-recovery").is_some());
    assert!(opened.cx.debug_bounds("footer-provider-usage").is_none());
}

#[gpui::test]
fn a_limit_that_has_reset_offers_resume_which_sends_continue(cx: &mut gpui::TestAppContext) {
    let mut opened = opened(cx);
    opened.view.update(opened.cx, |view, cx| {
        view.step(limited(1), cx);
    });
    assert!(
        opened
            .cx
            .debug_bounds("usage-limit-resume-at-reset")
            .is_none()
    );
    click(opened.cx, "usage-limit-resume");
    assert!(error(&mut opened).is_some_and(|error| error.starts_with("Sending failed")));
    let returned = opened
        .view
        .read_with(opened.cx, |view, cx| view.draft(cx).map(|draft| draft.text));
    assert_eq!(returned.as_deref(), Some(CONTINUE_PROMPT));
}

#[gpui::test]
fn the_notice_joins_the_composer_above_its_flat_edge(cx: &mut gpui::TestAppContext) {
    let opened = opened(cx);
    opened.view.update(opened.cx, |view, cx| {
        view.step(limited(1), cx);
    });
    opened.cx.update(|window, _| window.refresh());
    opened.cx.run_until_parked();
    let pill = opened
        .cx
        .debug_bounds("composer-pill")
        .expect("composer pill");
    opened.cx.update(|window, cx| {
        let theme = minicode_ui::theme(cx);
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let composer = quads.iter().find(|quad| {
            quad.background == gpui::solid_background(theme.surface_raise)
                && (quad.bounds.origin.x.0 / scale - f32::from(pill.left())).abs() < 1.
                && (quad.bounds.origin.y.0 / scale - f32::from(pill.top())).abs() < 1.
        }).expect("painted composer");
        let banner = quads.iter().find(|quad| {
            quad.background == gpui::solid_background(theme.needs_tint)
        }).expect("painted usage notice");
        let left = banner.bounds.origin.x.0 / scale;
        let right = (banner.bounds.origin.x.0 + banner.bounds.size.width.0) / scale;
        let radius = composer.corner_radii.top_left.0 / scale;
        assert!(left >= f32::from(pill.left()) + radius,
            "notice left {left} extends into the composer's curved corner: {pill:?}, radius {radius}");
        assert!(right <= f32::from(pill.right()) - radius,
            "notice right {right} extends into the composer's curved corner: {pill:?}, radius {radius}");
    });
}

#[cfg(target_os = "macos")]
struct LimitCapturePage(Entity<SessionView>);

#[cfg(target_os = "macos")]
impl Render for LimitCapturePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(minicode_ui::theme(cx).bg)
            .flex()
            .child(self.0.clone())
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "off-screen usage notice join; USAGE_LIMIT_CAPTURE_OUT saves the frames"]
fn capture_usage_limit_corners() {
    let out = std::path::PathBuf::from(
        std::env::var_os("USAGE_LIMIT_CAPTURE_OUT").expect("capture output"),
    );
    std::fs::create_dir_all(&out).expect("capture directory");
    let data = tempfile::tempdir().expect("isolated preferences");
    let runtime = minicode_connection::runtime().expect("runtime");
    let handle = runtime.handle().clone();
    let mut capture = minicode_launch::headless::Capture::new(minicode_ui::IconAssets);
    capture.app().update(|cx| {
        crate::settings::runtime::init(data.path(), cx);
        minicode_ui::screenshot::enter_capture_mode(cx);
    });
    let opened = Rc::new(std::cell::RefCell::new(None));
    let staged = opened.clone();
    capture.open(gpui::WindowAppearance::Dark, move |_, cx| {
        let machines = cx.new(|_| {
            minicode_connection::machines::Machines::new(handle, crate::app::client_options())
        });
        let machine = Machine {
            machines,
            id: minicode_connection::machines::MachineId("atlas".into()),
        };
        let composer = cx.new(|cx| Composer::new(None, false, machine.clone(), cx));
        identify_machine(&composer, cx);
        let key = DraftKey {
            environment_id: "atlas".into(),
            session_id: "s-1".into(),
        };
        let view = cx.new(|cx| {
            SessionView::new(
                key,
                "row-1".into(),
                composer,
                machine,
                Rc::new(Clock::system()),
                cx,
            )
        });
        *staged.borrow_mut() = Some(view.clone());
        LimitCapturePage(view)
    });
    let view = opened.borrow().clone().expect("session view");
    for (name, state) in [
        ("reset", limited(1)),
        ("waiting", limited(unix_ms() + 50 * 60 * 1000)),
        ("unknown", limited_by(json!({}))),
        (
            "signed-out",
            limited_turn(
                serde_json::Value::Null,
                json!([
                    {"id":"auth","role":"system","text":"Provider refused the request","notice":"error","authRequired":true}
                ]),
            ),
        ),
    ] {
        view.update(capture.app(), |view, cx| view.step(state, cx));
        capture.settle("usage limit notice above composer");
        capture.save_png(&out.join(format!("usage-limit-{name}.png")));
    }
}
