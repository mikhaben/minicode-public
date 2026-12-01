use std::path::PathBuf;
use std::time::Duration;

use gpui::{ExternalPaths, FileDropEvent, Point, VisualTestContext, point, px};

use super::*;
use crate::composer::tide::Stage;
use crate::question_form::{QUESTION_OTHER_FIELD, QuestionForm};

fn conversation() -> serde_json::Value {
    json!([
        { "role": "user", "id": "u1", "text": "Is the pricing fix up?",
          "turn": { "runId": "r1", "state": "settled" } },
        { "role": "assistant", "id": "a1",
          "text": "The pricing fix is up: PR #2007 against develop, one commit." },
        { "role": "user", "id": "u2", "text": "Attach the spec and the tiers before review.",
          "turn": { "runId": "r2", "state": "settled" } },
        { "role": "assistant", "id": "a2",
          "text": "Send them over and I'll check the tiers against the spec." }
    ])
}

fn loaded(cx: &mut gpui::TestAppContext) -> Opened<'_> {
    let opened = opened(cx);
    opened.view.update(opened.cx, |view, cx| {
        view.step(snapshot(conversation()), cx)
    });
    draw(opened.cx);
    opened
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn pass(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    draw(cx);
}

fn stage(opened: &mut Opened) -> Stage {
    opened
        .view
        .read_with(opened.cx, |view, _| view.tide.stage())
}

fn spots(opened: &mut Opened) -> (Point<gpui::Pixels>, Point<gpui::Pixels>) {
    let dock = opened
        .cx
        .debug_bounds("session-dock")
        .expect("the composer dock");
    (point(dock.center().x, px(24.)), dock.center())
}

fn file(dir: &tempfile::TempDir, name: &str, bytes: u64) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::File::create(&path)
        .expect("a synthetic file")
        .set_len(bytes)
        .expect("its size");
    path
}

fn enter(cx: &mut VisualTestContext, at: Point<gpui::Pixels>, paths: Vec<PathBuf>) {
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths: ExternalPaths(paths.into()),
    });
    draw(cx);
}

fn composer_of(opened: &mut Opened) -> Entity<Composer> {
    opened
        .view
        .read_with(opened.cx, |view, _| view.composer().clone())
}

fn asking_over_the_conversation() -> Result<Step<SessionTopic>, CommandError> {
    Ok(Step::Snapshot {
        data: serde_json::from_value(json!({ "kind": "snapshot", "value": {
            "projectId": "p", "app": "minicode", "revision": 1, "status": "idle",
            "createdAt": 0, "updatedAt": 0,
            "session": {
                "id": "s-1", "harness": "claude", "model": "", "modelSettings": {},
                "runtimeMode": "supervised", "title": "S", "cwd": "/work/atlas",
                "blocks": conversation(),
                "pendingQuestion": {
                    "requestId": "q-1", "title": "Next",
                    "questions": [{ "id": "next",
                        "prompt": "Which approach should the pricing fix take?",
                        "multiSelect": false, "allowCustom": true,
                        "options": [{ "id": "small", "label": "Small patch" },
                            { "id": "full", "label": "Full rewrite" }] }]
                }
            }
        }}))
        .expect("a session snapshot with a pending question"),
        cursor: "c1".into(),
    })
}

fn asked(cx: &mut gpui::TestAppContext) -> (Opened<'_>, Entity<QuestionForm>) {
    let opened = opened(cx);
    opened.view.update(opened.cx, |view, cx| {
        view.step(asking_over_the_conversation(), cx)
    });
    draw(opened.cx);
    let form = opened
        .view
        .read_with(opened.cx, |view, _| view.question_forms().first().cloned())
        .expect("the pending question is asked");
    (opened, form)
}

fn below_the_horizon(opened: &mut Opened) -> Point<gpui::Pixels> {
    let dock = opened
        .cx
        .debug_bounds("session-dock")
        .expect("the composer dock");
    point(dock.center().x, dock.bottom() - px(12.))
}

fn answer_files(opened: &mut Opened, form: &Entity<QuestionForm>) -> usize {
    form.read_with(opened.cx, |form, _| {
        form.pages().files.values().flatten().count()
    })
}

#[gpui::test]
fn files_dragged_over_the_pane_raise_the_tide_arm_below_the_horizon_and_land_as_cards(
    cx: &mut gpui::TestAppContext,
) {
    let mut opened = loaded(cx);
    let composer = composer_of(&mut opened);
    let field = composer.read_with(opened.cx, |composer, _| composer.field().clone());
    field.update(opened.cx, |field, cx| {
        field.set_text("Keep this draft".to_owned(), cx);
        field.select(minicode_ui::field::Selection::caret(4), cx);
    });
    let caret = field.read_with(opened.cx, |field, _| field.selection().clone());
    let (upper, lower) = spots(&mut opened);
    assert!(opened.cx.debug_bounds("drop-tide").is_none());
    let dir = tempfile::tempdir().expect("a temporary folder");
    enter(opened.cx, upper, vec![file(&dir, "notes.txt", 9)]);
    assert_eq!(stage(&mut opened), Stage::Risen);
    assert!(opened.cx.debug_bounds("drop-tide").is_some());
    assert!(opened.cx.debug_bounds("drop-tide-face").is_some());
    opened
        .cx
        .simulate_event(FileDropEvent::Pending { position: lower });
    draw(opened.cx);
    assert_eq!(stage(&mut opened), Stage::Armed);
    opened
        .cx
        .simulate_event(FileDropEvent::Submit { position: lower });
    assert_eq!(stage(&mut opened), Stage::Sinking { dropped: true });
    pass(opened.cx, 500);
    assert_eq!(stage(&mut opened), Stage::Idle);
    assert!(opened.cx.debug_bounds("drop-tide").is_none());
    assert_eq!(
        composer.read_with(opened.cx, |composer, _| composer.files().len()),
        1
    );
    assert!(opened.cx.debug_bounds("composer-file-notes.txt").is_some());
    field.read_with(opened.cx, |field, _| {
        assert_eq!(field.text(), "Keep this draft");
        assert_eq!(field.selection(), &caret);
    });
}

#[gpui::test]
fn leaving_the_window_or_pressing_escape_sinks_the_tide_with_nothing_attached(
    cx: &mut gpui::TestAppContext,
) {
    let mut opened = loaded(cx);
    let composer = composer_of(&mut opened);
    let (_, lower) = spots(&mut opened);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let notes = file(&dir, "notes.txt", 9);
    enter(opened.cx, lower, vec![notes.clone()]);
    assert_eq!(stage(&mut opened), Stage::Armed);
    opened.cx.simulate_event(FileDropEvent::Exited);
    draw(opened.cx);
    assert_eq!(stage(&mut opened), Stage::Sinking { dropped: false });
    pass(opened.cx, 500);
    assert_eq!(stage(&mut opened), Stage::Idle);
    opened.cx.update(|window, cx| {
        window.focus(&composer.read(cx).field().focus_handle(cx), cx);
    });
    enter(opened.cx, lower, vec![notes]);
    assert_eq!(stage(&mut opened), Stage::Armed);
    opened.cx.simulate_keystrokes("escape");
    assert_eq!(stage(&mut opened), Stage::Sinking { dropped: false });
    assert!(!opened.cx.update(|_, cx| cx.has_active_drag()));
    pass(opened.cx, 500);
    assert_eq!(stage(&mut opened), Stage::Idle);
    assert!(composer.read_with(opened.cx, |composer, _| composer.files().is_empty()));
}

#[gpui::test]
fn a_drop_above_the_horizon_attaches_nothing(cx: &mut gpui::TestAppContext) {
    let mut opened = loaded(cx);
    let composer = composer_of(&mut opened);
    let (upper, _) = spots(&mut opened);
    let dir = tempfile::tempdir().expect("a temporary folder");
    enter(opened.cx, upper, vec![file(&dir, "notes.txt", 9)]);
    opened
        .cx
        .simulate_event(FileDropEvent::Submit { position: upper });
    assert_eq!(stage(&mut opened), Stage::Sinking { dropped: false });
    pass(opened.cx, 500);
    assert!(composer.read_with(opened.cx, |composer, _| composer.files().is_empty()));
}

#[gpui::test]
fn a_file_over_the_limit_names_the_limit_over_the_target_and_attaches_nothing(
    cx: &mut gpui::TestAppContext,
) {
    let mut opened = loaded(cx);
    let composer = composer_of(&mut opened);
    let (_, lower) = spots(&mut opened);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let recording = file(&dir, "recording.mov", 21 * 1024 * 1024);
    enter(opened.cx, lower, vec![recording]);
    assert_eq!(stage(&mut opened), Stage::Armed);
    assert!(opened.cx.debug_bounds("drop-tide-refused").is_some());
    assert!(opened.cx.debug_bounds("drop-tide-face").is_none());
    opened
        .cx
        .simulate_event(FileDropEvent::Submit { position: lower });
    assert_eq!(stage(&mut opened), Stage::Sinking { dropped: false });
    pass(opened.cx, 500);
    composer.read_with(opened.cx, |composer, _| {
        assert!(composer.files().is_empty());
        let notice = composer.file_notice().expect("the refusal");
        assert!(
            notice.contains("blob_upload_bytes=20971520") && notice.contains("recording.mov"),
            "{notice}"
        );
    });
}

struct Covered {
    view: Entity<SessionView>,
    dialog: bool,
}

impl Render for Covered {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(self.view.clone())
            .when(self.dialog, |host| {
                host.child(div().id("covering-dialog").absolute().inset_0().occlude())
            })
    }
}

#[gpui::test]
fn a_file_dragged_over_a_dialog_covering_the_pane_raises_nothing(cx: &mut gpui::TestAppContext) {
    let theme = minicode_theme::derive_theme(&minicode_theme::DEFAULT_APPEARANCE);
    cx.update(|cx| {
        minicode_ui::field::bind_keys(cx);
        cx.set_global(minicode_ui::FieldColors::minicode(&theme));
        cx.set_global(theme);
    });
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let machines = cx.new(|_| {
        minicode_connection::machines::Machines::new(
            runtime.handle().clone(),
            crate::app::client_options(),
        )
    });
    let (host, cx) = cx.add_window_view(move |_, cx| {
        let machine = Machine {
            machines,
            id: minicode_connection::machines::MachineId("atlas".into()),
        };
        let composer = cx.new(|cx| Composer::new(None, false, machine.clone(), cx));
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
        view.update(cx, |view, cx| view.step(snapshot(conversation()), cx));
        Covered { view, dialog: true }
    });
    draw(cx);
    let view = host.read_with(cx, |host, _| host.view.clone());
    let lower = point(
        px(400.),
        cx.update(|window, _| window.viewport_size().height) - px(80.),
    );
    let dir = tempfile::tempdir().expect("a temporary folder");
    enter(cx, lower, vec![file(&dir, "notes.txt", 9)]);
    let tide = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.tide.stage());
    assert_eq!(tide(cx), Stage::Idle);
    host.update(cx, |host, cx| {
        host.dialog = false;
        cx.notify();
    });
    cx.simulate_event(FileDropEvent::Pending { position: lower });
    draw(cx);
    assert_eq!(tide(cx), Stage::Armed);
    host.update(cx, |host, cx| {
        host.dialog = true;
        cx.notify();
    });
    draw(cx);
    cx.simulate_event(FileDropEvent::Pending { position: lower });
    draw(cx);
    assert_eq!(tide(cx), Stage::Sinking { dropped: false });
}

#[gpui::test]
fn a_pending_question_fades_and_lowers_with_the_composer_under_the_tide_and_lights_no_drop_zone_of_its_own(
    cx: &mut gpui::TestAppContext,
) {
    let (mut opened, _) = asked(cx);
    click(opened.cx, "question-option-__custom__");
    assert!(opened.cx.debug_bounds(QUESTION_OTHER_FIELD).is_some());
    let tops = |opened: &mut Opened| {
        let form = opened
            .cx
            .debug_bounds("question-form")
            .expect("the question");
        let composer = opened.cx.debug_bounds("composer").expect("the composer");
        (form.top(), composer.top())
    };
    let (form_before, composer_before) = tops(&mut opened);
    let (upper, _) = spots(&mut opened);
    let dir = tempfile::tempdir().expect("a temporary folder");
    enter(opened.cx, upper, vec![file(&dir, "notes.txt", 9)]);
    pass(opened.cx, 500);
    assert_eq!(stage(&mut opened), Stage::Risen);
    let (form_after, composer_after) = tops(&mut opened);
    assert!(
        composer_after > composer_before,
        "the dock lowers as it fades"
    );
    assert_eq!(
        form_after - form_before,
        composer_after - composer_before,
        "the question card fades with the composer instead of staying over the drop card"
    );
    assert!(
        opened.cx.debug_bounds("composer-drop").is_none(),
        "the written answer lights no drop zone of its own over the drop card"
    );
}

#[gpui::test]
fn a_file_dropped_on_the_tide_lands_in_an_open_written_answer_and_otherwise_in_the_composer(
    cx: &mut gpui::TestAppContext,
) {
    let (mut opened, form) = asked(cx);
    let composer = composer_of(&mut opened);
    let lower = below_the_horizon(&mut opened);
    let dir = tempfile::tempdir().expect("a temporary folder");
    enter(opened.cx, lower, vec![file(&dir, "spec.txt", 9)]);
    assert_eq!(stage(&mut opened), Stage::Armed);
    opened
        .cx
        .simulate_event(FileDropEvent::Submit { position: lower });
    pass(opened.cx, 500);
    assert_eq!(
        composer.read_with(opened.cx, |composer, _| composer.files().len()),
        1,
        "with Other closed the composer takes the file"
    );
    assert_eq!(answer_files(&mut opened, &form), 0);
    click(opened.cx, "question-option-__custom__");
    let lower = below_the_horizon(&mut opened);
    enter(opened.cx, lower, vec![file(&dir, "answer.txt", 9)]);
    assert_eq!(stage(&mut opened), Stage::Armed);
    opened
        .cx
        .simulate_event(FileDropEvent::Submit { position: lower });
    pass(opened.cx, 500);
    assert_eq!(
        answer_files(&mut opened, &form),
        1,
        "with Other open the written answer takes the file"
    );
    assert_eq!(
        composer.read_with(opened.cx, |composer, _| composer.files().len()),
        1,
        "the composer keeps only its earlier file"
    );
}

#[cfg(target_os = "macos")]
const OTHER_ROW: Point<gpui::Pixels> = point(px(450.), px(612.));

#[cfg(target_os = "macos")]
#[test]
#[ignore = "off-screen capture of the Tide drop states; DROP_TIDE_CAPTURE_OUT saves the frames"]
fn capture_drop_tide_states() {
    use crate::session_view::scroll_perf_tests::bench;
    use gpui::{AppContext as _, PlatformInput};
    let runtime = minicode_connection::runtime().expect("isolated runtime");
    let mut capture = minicode_launch::headless::Capture::new(minicode_ui::IconAssets);
    let data = tempfile::tempdir().expect("isolated preferences");
    capture.app().update(|cx| {
        crate::settings::runtime::init(data.path(), cx);
        minicode_ui::screenshot::enter_capture_mode(cx);
    });
    let machines = capture.app().new(|_| {
        minicode_connection::machines::Machines::new(
            runtime.handle().clone(),
            crate::app::client_options(),
        )
    });
    let open = |capture: &mut minicode_launch::headless::Capture, height: f32| {
        let machines = machines.clone();
        capture
            .app()
            .open_window(gpui::size(px(900.), px(height)), move |_, cx| {
                let machine = Machine {
                    machines,
                    id: minicode_connection::machines::MachineId("synthetic".into()),
                };
                let composer = cx.new(|cx| Composer::new(None, false, machine.clone(), cx));
                cx.new(|cx| {
                    SessionView::new(
                        DraftKey {
                            environment_id: "synthetic".into(),
                            session_id: "s-1".into(),
                        },
                        "s-1".into(),
                        composer,
                        machine,
                        Rc::new(Clock::system()),
                        cx,
                    )
                })
            })
            .expect("off-screen SessionView")
    };
    let window = open(&mut capture, 640.);
    window
        .update(capture.app(), |view, _, cx| {
            view.step(snapshot(conversation()), cx)
        })
        .expect("seed the conversation");
    bench::settle(&mut capture, window.into());
    let dir = tempfile::tempdir().expect("synthetic files");
    let spec = file(&dir, "pricing-spec.png", 186_368);
    let tiers = file(&dir, "tiers.csv", 4_096);
    let notes = file(&dir, "migration-notes.md", 9_216);
    let recording = file(&dir, "checkout-recording.mov", 148 * 1024 * 1024);
    let (upper, lower) = (point(px(450.), px(120.)), point(px(450.), px(470.)));
    let out = std::env::var_os("DROP_TIDE_CAPTURE_OUT").map(PathBuf::from);
    let mut idle = None;
    let current = std::cell::Cell::new(window);
    let mut step = |capture: &mut minicode_launch::headless::Capture,
                    name: &str,
                    event: Option<FileDropEvent>,
                    want: Stage| {
        let window = current.get();
        if let Some(event) = event {
            capture
                .app()
                .update_window(window.into(), |_, window, cx| {
                    window.dispatch_event(PlatformInput::FileDrop(event), cx);
                })
                .expect("dispatch the drag");
        }
        bench::settle(capture, window.into());
        let stage = window
            .update(capture.app(), |view, _, _| view.tide.stage())
            .expect("read the tide");
        assert_eq!(stage, want, "{name}");
        let image = capture
            .app()
            .capture_screenshot(window.into())
            .expect("a drop state image");
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).expect("capture folder");
            image
                .save(dir.join(format!("drop-tide-{name}.png")))
                .expect("save capture");
        }
        match &idle {
            None => idle = Some(image),
            Some(idle) => assert!(*idle != image, "{name} draws differently from idle"),
        }
    };
    let entered = |at: Point<gpui::Pixels>, paths: &[&PathBuf]| {
        Some(FileDropEvent::Entered {
            position: at,
            paths: ExternalPaths(paths.iter().map(|path| (*path).clone()).collect()),
        })
    };
    step(&mut capture, "1-idle", None, Stage::Idle);
    step(
        &mut capture,
        "2-in-window",
        entered(upper, &[&spec]),
        Stage::Risen,
    );
    step(
        &mut capture,
        "3-over-target",
        Some(FileDropEvent::Pending { position: lower }),
        Stage::Armed,
    );
    step(
        &mut capture,
        "4-dropped",
        Some(FileDropEvent::Submit { position: lower }),
        Stage::Idle,
    );
    step(
        &mut capture,
        "5-over-target-three",
        entered(lower, &[&spec, &tiers, &notes]),
        Stage::Armed,
    );
    step(
        &mut capture,
        "6-cancelled",
        Some(FileDropEvent::Exited),
        Stage::Idle,
    );
    step(
        &mut capture,
        "7-over-target-refused",
        entered(lower, &[&recording]),
        Stage::Armed,
    );
    step(
        &mut capture,
        "8-refused-dropped",
        Some(FileDropEvent::Submit { position: lower }),
        Stage::Idle,
    );
    let asked = open(&mut capture, 760.);
    asked
        .update(capture.app(), |view, _, cx| {
            view.step(asking_over_the_conversation(), cx)
        })
        .expect("ask a question");
    current.set(asked);
    step(&mut capture, "q1-question-idle", None, Stage::Idle);
    step(
        &mut capture,
        "q2-question-in-window",
        entered(upper, &[&spec]),
        Stage::Risen,
    );
    step(
        &mut capture,
        "q3-question-over-target",
        Some(FileDropEvent::Pending { position: lower }),
        Stage::Armed,
    );
    step(
        &mut capture,
        "q4-question-cancelled",
        Some(FileDropEvent::Exited),
        Stage::Idle,
    );
    for input in [
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: OTHER_ROW,
            modifiers: gpui::Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        }),
        PlatformInput::MouseUp(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position: OTHER_ROW,
            modifiers: gpui::Modifiers::none(),
            click_count: 1,
        }),
    ] {
        capture
            .app()
            .update_window(asked.into(), |_, window, cx| {
                window.dispatch_event(input, cx);
            })
            .expect("click Other");
    }
    bench::settle(&mut capture, asked.into());
    let form = asked
        .update(capture.app(), |view, _, _| {
            view.question_forms().first().cloned()
        })
        .expect("the window is open")
        .expect("the question");
    assert!(
        capture.app().update(|cx| form.read(cx).takes_tide_drop()),
        "the click at {OTHER_ROW:?} opens Other"
    );
    capture.app().update(|cx| {
        form.update(cx, |form, cx| {
            form.other_answer().update(cx, |field, cx| {
                field.set_text("Patch the tiers table first", cx)
            })
        })
    });
    step(&mut capture, "q5-other-idle", None, Stage::Idle);
    step(
        &mut capture,
        "q6-other-in-window",
        entered(upper, &[&tiers]),
        Stage::Risen,
    );
    step(
        &mut capture,
        "q7-other-over-target",
        Some(FileDropEvent::Pending { position: lower }),
        Stage::Armed,
    );
    step(
        &mut capture,
        "q8-other-dropped",
        Some(FileDropEvent::Submit { position: lower }),
        Stage::Idle,
    );
    let answered = asked
        .update(capture.app(), |_, _, cx| {
            form.read(cx).pages().files.values().flatten().count()
        })
        .expect("the window is open");
    assert_eq!(answered, 1, "the dropped file lands in the written answer");
    current.set(window);
    capture.app().update(|cx| {
        let theme = minicode_theme::derive_theme(&minicode_theme::Appearance {
            accent: Some(minicode_theme::Rgb {
                r: 0xf5,
                g: 0x9e,
                b: 0x0b,
            }),
            ..minicode_theme::DEFAULT_APPEARANCE
        });
        cx.set_global(minicode_ui::FieldColors::minicode(&theme));
        cx.set_global(theme);
    });
    step(
        &mut capture,
        "9-custom-accent-in-window",
        entered(upper, &[&spec]),
        Stage::Risen,
    );
    step(
        &mut capture,
        "10-custom-accent-over-target",
        Some(FileDropEvent::Pending { position: lower }),
        Stage::Armed,
    );
    capture.app().update(|cx| {
        cx.remove_global::<minicode_ui::screenshot::CaptureMode>();
    });
    capture
        .app()
        .update_window(window.into(), |_, window, cx| {
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Exited), cx);
        })
        .expect("dismiss the overlay");
    let mut previous = 0;
    for at in [0, 100, 200, 380] {
        capture
            .app()
            .advance_clock(Duration::from_millis(at - previous));
        capture.app().run_until_parked();
        capture
            .app()
            .update_window(window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
            })
            .expect("fade frame");
        if let Some(out) = &out {
            capture
                .app()
                .capture_screenshot(window.into())
                .expect("fade image")
                .save(out.join(format!("drop-tide-exit-{at}.png")))
                .expect("save fade");
        }
        previous = at;
    }
}
