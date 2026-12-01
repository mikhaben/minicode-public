use super::*;
use std::cell::RefCell;
use std::time::{Duration, Instant};

#[path = "../../../../crates/ui/tests/support/scroll_perf.rs"]
pub(crate) mod bench;

const GLIDE_FRAME: Duration = Duration::from_micros(8_333);

thread_local! {
    static RENDERED_ROWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn note_rendered_row(index: usize) {
    RENDERED_ROWS.with_borrow_mut(|rows| rows.push(index));
}

fn take_rendered_rows() -> Vec<usize> {
    RENDERED_ROWS.with_borrow_mut(std::mem::take)
}

#[test]
#[ignore = "optimized off-screen scroll measurement; run explicitly with --release --ignored --nocapture"]
fn scroll_session_feed() {
    measure_session(TranscriptLayout::Chat, "minicode-feed");
}

#[test]
#[ignore = "optimized off-screen scroll measurement; run explicitly with --release --ignored --nocapture"]
fn scroll_full_transcript() {
    measure_session(TranscriptLayout::Full, "minicode-transcript");
}

fn measure_session(layout: TranscriptLayout, surface: &str) {
    for count in bench::counts() {
        let mut world = open_world(layout, count);
        bench::measure(
            &mut world.capture,
            world.window.into(),
            &world.list,
            surface,
            count,
        );
    }
}

struct World {
    capture: minicode_launch::headless::Capture,
    window: gpui::WindowHandle<SessionView>,
    list: gpui::ListState,
    _runtime: tokio::runtime::Runtime,
    _data: tempfile::TempDir,
}

fn open_world(layout: TranscriptLayout, count: usize) -> World {
    let runtime = minicode_connection::runtime().expect("isolated runtime");
    let mut capture = minicode_launch::headless::Capture::new(minicode_ui::IconAssets);
    let data = tempfile::tempdir().expect("isolated preferences");
    capture
        .app()
        .update(|cx| crate::settings::runtime::init(data.path(), cx));
    let machines = capture.app().new(|_| {
        minicode_connection::machines::Machines::new(
            runtime.handle().clone(),
            crate::app::client_options(),
        )
    });
    let window = capture
        .app()
        .open_window(bench::VIEWPORT, |_, cx| {
            let machine = Machine {
                machines,
                id: minicode_connection::machines::MachineId("synthetic".into()),
            };
            let composer = cx.new(|cx| Composer::new(None, false, machine.clone(), cx));
            cx.new(|cx| {
                SessionView::new(
                    DraftKey {
                        environment_id: "synthetic".into(),
                        session_id: "scroll".into(),
                    },
                    "scroll".into(),
                    composer,
                    machine,
                    Rc::new(Clock::system()),
                    cx,
                )
            })
        })
        .expect("off-screen SessionView");
    bench::settle(&mut capture, window.into());
    let session = bench::session(count, "minicode");
    let list = window
        .update(capture.app(), |view, _, cx| {
            view.chat.layout = layout;
            view.transcript
                .set_image("scroll-image".into(), bench::image(cx));
            view.seed(session, cx);
            view.error = None;
            assert!(matches!(view.reading, Reading::Loaded));
            cx.notify();
            view.transcript.feed().state().clone()
        })
        .expect("seed actual SessionView");
    World {
        capture,
        window,
        list,
        _runtime: runtime,
        _data: data,
    }
}

#[derive(Clone, Copy, Debug)]
enum Glide {
    PreviousPrompt,
    FarPrompt,
    Latest,
}

#[test]
#[ignore = "optimized off-screen prompt glide measurement; run explicitly with --release --ignored --nocapture"]
fn glide_over_the_feed() {
    for count in bench::counts() {
        let mut world = open_world(TranscriptLayout::Chat, count);
        bench::settle(&mut world.capture, world.window.into());
        for glide in [
            Glide::PreviousPrompt,
            Glide::PreviousPrompt,
            Glide::FarPrompt,
            Glide::PreviousPrompt,
            Glide::Latest,
        ] {
            measure_glide(&mut world, glide, count);
        }
    }
}

fn measure_glide(world: &mut World, glide: Glide, count: usize) {
    let window = world.window;
    window
        .update(world.capture.app(), |view, window, cx| match glide {
            Glide::PreviousPrompt => {
                let at = view.position.0;
                let id = view.prompts[at.saturating_sub(1)].id.clone();
                view.jump_to_prompt(&id, window, cx);
            }
            Glide::FarPrompt => {
                let id = view.prompts[view.prompts.len() / 2].id.clone();
                view.jump_to_prompt(&id, window, cx);
            }
            Glide::Latest => view.jump_to_latest(window, cx),
        })
        .expect("headless window");
    gpui::frame_stats::enable();
    gpui::frame_stats::take();
    take_rendered_rows();
    let mut frames = Vec::new();
    let mut repeated = 0;
    let mut rows = Vec::new();
    loop {
        let started = Instant::now();
        world.capture.app().advance_clock(GLIDE_FRAME);
        world
            .capture
            .app()
            .update_window(window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
            })
            .expect("headless window");
        world.capture.app().run_until_parked();
        frames.push(started.elapsed().as_secs_f64() * 1000.);
        let mut rendered = take_rendered_rows();
        rows.push(rendered.len());
        rendered.sort_unstable();
        let total = rendered.len();
        rendered.dedup();
        repeated += total - rendered.len();
        let running = window
            .read_with(world.capture.app(), |view, _| {
                view.transcript.feed().glide().is_running()
            })
            .expect("headless window");
        if !running {
            break;
        }
        assert!(frames.len() < 200, "{glide:?} never landed");
    }
    let mut sorted = frames.clone();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
    let budget = GLIDE_FRAME.as_secs_f64() * 1000.;
    eprintln!(
        "{}",
        serde_json::json!({
            "surface": "minicode-feed-glide",
            "items": count,
            "glide": format!("{glide:?}"),
            "frames": frames.len(),
            "p50_ms": at(0.5), "p95_ms": at(0.95), "p99_ms": at(0.99), "max_ms": sorted[sorted.len() - 1],
            "over_120hz": frames.iter().filter(|ms| **ms > budget).count(),
            "rows_rendered_max": rows.iter().max(),
            "rows_rendered_twice_in_a_frame": repeated,
        })
    );
}
