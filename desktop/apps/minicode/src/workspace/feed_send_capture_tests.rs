use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, AppContext, Context, Entity, IntoElement, PlatformInput, Render, ScrollDelta,
    ScrollWheelEvent, Window, WindowAppearance, point, px,
};
use minicode_connection::link::ConnectInfo;
use minicode_connection::machines::Machines;
use minicode_launch::Screenshot;
use minicode_launch::headless::Capture;
use minicode_launch::parity::parse_actions;

use super::*;
use crate::app::{MainWindow, client_options, main_shell};
use crate::machine::Machine;
use crate::support;

pub(super) const STEP: Duration = Duration::from_millis(120);

struct Root(Entity<crate::offline::Shell>);

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

pub(super) struct Strip {
    pub(super) capture: Capture,
    pub(super) window: AnyWindowHandle,
    pub(super) workspace: Entity<Workspace>,
    out: PathBuf,
    shot: u32,
    _server: support::MockServer,
    _runtime: tokio::runtime::Runtime,
    _data: tempfile::TempDir,
}

impl Strip {
    pub(super) fn frame(&mut self, elapsed: Duration) {
        let window = self.window;
        std::thread::sleep(elapsed);
        self.capture.app().advance_clock(elapsed);
        self.capture
            .app()
            .update_window(window, |_, window, cx| {
                window.refresh();
                window.simulate_next_frame(cx);
            })
            .expect("the capture window is open");
        self.capture.app().run_until_parked();
    }

    pub(super) fn save(&mut self, name: &str) {
        self.frame(STEP);
        self.shot += 1;
        let path = self.out.join(format!("{:02}-{name}.png", self.shot));
        self.capture.save_png(&path);
    }

    fn scroll(&mut self, dy: f32) {
        let window = self.window;
        let size = self
            .capture
            .app()
            .update_window(window, |_, window, _| window.viewport_size())
            .expect("the capture window is open");
        let at = point(size.width * 0.6, size.height * 0.4);
        self.capture
            .app()
            .update_window(window, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::ScrollWheel(ScrollWheelEvent {
                        position: at,
                        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .expect("the capture window is open");
        self.capture.app().run_until_parked();
    }
}

fn open(out: &std::path::Path) -> Strip {
    open_served(out, support::serve("demo"))
}

pub(super) fn open_served(out: &std::path::Path, server: support::MockServer) -> Strip {
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let data = tempfile::tempdir().expect("an isolated data root");
    let state = "minicode-rail-demo";
    let parity = minicode_launch::parity_state(state).expect("the rail capture state");
    crate::device::seed_parity_settings(data.path(), &parity.storage).expect("synthetic settings");
    let mut capture = Capture::new(minicode_ui::IconAssets);
    capture
        .app()
        .update(|cx| crate::settings::runtime::init(data.path(), cx));
    let staged = Rc::new(Cell::new(false));
    let done = staged.clone();
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let handle = runtime.handle().clone();
    let data_root = data.path().to_owned();
    let shot = Screenshot {
        state: state.into(),
        out: out.join("stage.png"),
        actions: parse_actions(r#"[{"wait_id":"rail-new"}]"#).expect("rail readiness"),
    };
    let view = Rc::new(std::cell::RefCell::new(None));
    let opened = view.clone();
    capture.open(WindowAppearance::Dark, move |window, cx| {
        let machines = cx.new(|_| Machines::new(handle, client_options()));
        let machine = Machine::local(machines, source, cx);
        let shell = cx.new(|cx| {
            main_shell(
                MainWindow {
                    machine: Some(machine),
                    data_root,
                    screenshot: Some(shot),
                    drive: None,
                    glass: false,
                    global_hotkey: false,
                    notifications: crate::notifications::host::Effects::silent(),
                },
                window,
                cx,
            )
        });
        let workspace = shell.read(cx).workspace.clone();
        workspace.update(cx, |workspace, _| {
            workspace.when_staged(move |_, _| done.set(true));
        });
        *opened.borrow_mut() = Some(workspace);
        Root(shell)
    });
    capture.stage(&staged, state);
    capture.app().update(|cx| {
        cx.remove_global::<minicode_ui::screenshot::CaptureMode>();
        minicode_ui::locator::start_locating(cx);
    });
    let window = capture.app().update(|cx| cx.windows()[0]);
    let workspace = view.borrow().clone().expect("the staged workspace");
    Strip {
        capture,
        window,
        workspace,
        out: out.to_owned(),
        shot: 0,
        _server: server,
        _runtime: runtime,
        _data: data,
    }
}

#[test]
#[ignore = "off-screen frames of an anchored send scrolled during Undo; set FEED_SEND_CAPTURE_OUT to a scratch directory"]
fn capture_an_anchored_send_scrolled_during_undo() {
    let out = PathBuf::from(std::env::var("FEED_SEND_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("the proof directory");
    let mut strip = open(&out);
    let workspace = strip.workspace.clone();
    let window = strip.window;
    strip.capture.app().update(|cx| {
        workspace.update(cx, |workspace, _| {
            workspace
                .settings
                .set(crate::device::UNDO_SEND, "1")
                .expect("Undo enabled");
        });
    });
    strip
        .capture
        .app()
        .update_window(window, |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.open_id("session-rich", window, cx)
            });
        })
        .expect("the capture window is open");
    for _ in 0..20 {
        strip.frame(STEP);
    }
    strip.save("opened");
    strip
        .capture
        .replay(
            "send",
            parse_actions(
                r#"[{"type":"Tell me what changed in the rail and why","into_label":"Ask, build,"},{"key":"enter"}]"#,
            )
            .expect("send actions"),
        )
        .expect("the composer sends");
    strip.save("sent");
    for step in 0..4 {
        strip.save(&format!("sent-still-{step}"));
    }
    for step in 0..2 {
        strip.scroll(160.);
        strip.save(&format!("undo-scroll-up-{step}"));
    }
    for step in 0..2 {
        strip.scroll(-160.);
        strip.save(&format!("undo-scroll-down-{step}"));
    }
    for step in 0..2 {
        strip.save(&format!("after-{step}"));
    }
}

#[test]
#[ignore = "off-screen frames of a pending send, its settle, its Undo and a new chat's first send; set PENDING_SEND_CAPTURE_OUT to a scratch directory"]
fn capture_pending_sends_settling_leaving_and_starting_a_chat() {
    let out = PathBuf::from(std::env::var("PENDING_SEND_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("the proof directory");
    let mut strip = open(&out);
    let workspace = strip.workspace.clone();
    let window = strip.window;
    strip.capture.app().update(|cx| {
        workspace.update(cx, |workspace, _| {
            workspace
                .settings
                .set(crate::device::UNDO_SEND, "1")
                .expect("Undo enabled");
        });
    });
    strip
        .capture
        .app()
        .update_window(window, |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.open_id("session-rich", window, cx)
            });
        })
        .expect("the capture window is open");
    for _ in 0..20 {
        strip.frame(STEP);
    }
    let send = |strip: &mut Strip, text: &str| {
        strip
            .capture
            .replay(
                "send",
                parse_actions(&format!(
                    r#"[{{"type":"{text}","into_label":"Ask, build,"}},{{"key":"enter"}}]"#
                ))
                .expect("send actions"),
            )
            .expect("the composer sends");
    };
    send(&mut strip, "Take this one back");
    for step in 0..4 {
        strip.save(&format!("pending-{step}"));
    }
    strip
        .capture
        .replay(
            "undo",
            parse_actions(r#"[{"key":"escape"}]"#).expect("undo actions"),
        )
        .expect("Esc takes the message back");
    for step in 0..3 {
        strip.frame(Duration::from_millis(40));
        strip.save(&format!("leaving-{step}"));
    }
    strip
        .capture
        .replay(
            "clear",
            parse_actions(r#"[{"key":"cmd-a"},{"key":"backspace"}]"#).expect("clear actions"),
        )
        .expect("the restored draft clears");
    send(&mut strip, "Send this one for real");
    strip.save("held");
    for _ in 0..24 {
        strip.frame(STEP);
    }
    for step in 0..4 {
        strip.frame(Duration::from_millis(20));
        strip.save(&format!("settle-{step}"));
    }
    strip
        .capture
        .app()
        .update_window(window, |_, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.new_session(None, window, cx));
        })
        .expect("the capture window is open");
    for _ in 0..10 {
        strip.frame(STEP);
    }
    strip.save("new-chat");
    send(&mut strip, "Start a chat with this");
    for step in 0..4 {
        strip.save(&format!("new-chat-pending-{step}"));
    }
    for _ in 0..24 {
        strip.frame(STEP);
    }
    strip.save("new-chat-settled");
}
