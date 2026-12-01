use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext, Context, Entity, IntoElement, Render, Window, WindowAppearance};
use minicode_connection::link::ConnectInfo;
use minicode_connection::machines::Machines;
use minicode_connection::minicode_protocol::workspace::{FilesWriteText, WriteTextParams};
use minicode_launch::Screenshot;
use minicode_launch::headless::Capture;
use minicode_launch::parity::parse_actions;
use serde_json::{Value, json};

use crate::app::{MainWindow, client_options, main_shell};
use crate::machine::Machine;
use crate::support;

struct Root(Entity<crate::offline::Shell>);

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

fn replay(capture: &mut Capture, name: &str, actions: Value) {
    let actions = parse_actions(&actions.to_string()).expect("native file actions");
    if let Err(error) = capture.replay(name, actions) {
        let directory =
            PathBuf::from(std::env::var("EXPLORER_CAPTURE_OUT").expect("capture output"));
        capture.save_failure(&directory);
        panic!("{error:?}");
    }
}

fn bitmap() -> String {
    let pixels: Vec<u8> = (0..256 * 256)
        .flat_map(|pixel| {
            if (pixel % 256 / 32 + pixel / 256 / 32) % 2 == 0 {
                [32, 96, 127]
            } else {
                [127, 96, 32]
            }
        })
        .collect();
    let mut bytes = Vec::new();
    image::codecs::bmp::BmpEncoder::new(&mut bytes)
        .encode(&pixels, 256, 256, image::ExtendedColorType::Rgb8)
        .expect("the synthetic checkerboard encodes");
    String::from_utf8(bytes).expect("the BMP fixture has only ASCII bytes")
}

fn staged_shell(
    out: &std::path::Path,
    server: &support::MockServer,
    runtime: &tokio::runtime::Runtime,
) -> (Capture, tempfile::TempDir) {
    let data = tempfile::tempdir().expect("an isolated data root");
    let state = "minicode-view-files-editor-demo";
    let parity = minicode_launch::parity_state(state).expect("the editor capture state");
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
        actions: parse_actions(r#"[{"wait_id":"files-tree"}]"#).expect("Explorer readiness"),
    };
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
        shell.read(cx).workspace.clone().update(cx, |workspace, _| {
            workspace.when_staged(move |_, _| done.set(true));
        });
        Root(shell)
    });
    capture.stage(&staged, state);
    replay(
        &mut capture,
        "dismiss fixture updates",
        json!([{ "click_id": "harness-updates-dismiss" }]),
    );
    (capture, data)
}

#[test]
#[ignore = "off-screen Explorer proof; set EXPLORER_CAPTURE_OUT to a scratch directory"]
fn capture_explorer_file_kinds() {
    let out = PathBuf::from(std::env::var("EXPLORER_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("the proof directory");
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = support::serve("demo");
    let control = support::mock_fault::FaultControl::open(runtime.handle(), &server);
    let root = "/Users/demo/code/minicode";
    control.call::<FilesWriteText>(WriteTextParams {
        path: format!("{root}/icon.svg"),
        content: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"240\" height=\"160\">\n  <rect width=\"240\" height=\"160\" rx=\"24\" fill=\"goldenrod\"/>\n  <circle cx=\"120\" cy=\"80\" r=\"48\" fill=\"white\"/>\n</svg>\n".into(),
        expected: None,
    });
    control.call::<FilesWriteText>(WriteTextParams {
        path: format!("{root}/assets/checker.bmp"),
        content: bitmap(),
        expected: None,
    });
    let (mut capture, _data) = staged_shell(&out, &server, &runtime);
    capture.save_png(&out.join("stage.png"));
    let row = format!("file-row-{root}/assets");
    let window = capture.app().update(|cx| cx.windows()[0]);
    capture
        .app()
        .update_window(window, |_, window, cx| {
            minicode_ui::locator::start_locating(cx);
            let frame = minicode_ui::locator::fresh_frame(window, cx);
            minicode_ui::locator::stop_locating(cx);
            let position = frame
                .iter()
                .find(|located| located.id.as_deref() == Some(row.as_str()))
                .map(|located| located.bounds.center())
                .expect("the assets folder row is drawn");
            for input in [
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button: gpui::MouseButton::Right,
                    position,
                    modifiers: gpui::Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                    button: gpui::MouseButton::Right,
                    position,
                    modifiers: gpui::Modifiers::default(),
                    click_count: 1,
                }),
            ] {
                window.dispatch_event(input, cx);
            }
        })
        .expect("the capture window is open");
    capture.settle("file menu");
    capture.save_png(&out.join("file-menu.png"));
    replay(
        &mut capture,
        "close the file menu",
        json!([{ "key": "Escape" }]),
    );
    replay(
        &mut capture,
        "SVG source",
        json!([
            { "click_id": format!("file-row-{root}/icon.svg") },
            { "wait_id": "file-editor" }
        ]),
    );
    capture.settle("SVG source");
    capture.save_png(&out.join("svg-source.png"));
    capture.save_locators(&out.join("svg-source.json"));
    replay(
        &mut capture,
        "SVG preview",
        json!([{ "click_label": "Preview" }, { "wait_id": "file-editor" }]),
    );
    capture.settle("SVG preview");
    capture.save_png(&out.join("svg-preview.png"));
    replay(
        &mut capture,
        "raster image",
        json!([
            { "click_id": format!("file-row-{root}/assets") },
            { "click_id": format!("file-row-{root}/assets/checker.bmp") },
            { "wait_id": "image-file-picture" }
        ]),
    );
    capture.settle("raster image");
    capture.save_png(&out.join("image.png"));
    capture.save_locators(&out.join("image.json"));
    replay(
        &mut capture,
        "binary file",
        json!([
            { "click_id": format!("file-row-{root}/assets/archive.bin") },
            { "wait_id": "file-unreadable" }
        ]),
    );
    capture.settle("binary file");
    capture.save_png(&out.join("binary.png"));
    capture.save_locators(&out.join("binary.json"));
}

fn type_into_focus(capture: &mut Capture, text: &str) {
    let window = capture.app().update(|cx| cx.windows()[0]);
    capture
        .app()
        .update_window(window, |_, window, cx| {
            minicode_ui::locator::type_text(text, window, cx)
        })
        .expect("the capture window is open")
        .expect("the focused editor takes the typing");
}

fn disk(control: &support::mock_fault::FaultControl, path: &str) -> String {
    use minicode_connection::minicode_protocol::workspace::{FileParams, FilesReadText};
    control
        .call::<FilesReadText>(FileParams { path: path.into() })
        .content
}

#[test]
#[ignore = "off-screen editor save proof; set EXPLORER_CAPTURE_OUT to a scratch directory"]
fn capture_dotenv_command_s_save_states() {
    let out =
        PathBuf::from(std::env::var("EXPLORER_CAPTURE_OUT").expect("capture output")).join("save");
    std::fs::create_dir_all(&out).expect("the proof directory");
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = support::serve("demo");
    let control = support::mock_fault::FaultControl::open(runtime.handle(), &server);
    let dotenv = "/Users/demo/code/minicode/.env";
    control.call::<FilesWriteText>(WriteTextParams {
        path: dotenv.into(),
        content: "SYNTHETIC_FLAG=off\n".into(),
        expected: None,
    });
    let (mut capture, _data) = staged_shell(&out, &server, &runtime);
    replay(
        &mut capture,
        "open .env from Explorer",
        json!([
            { "click_id": format!("file-row-{dotenv}") },
            { "wait_id": "file-editor" }
        ]),
    );
    type_into_focus(&mut capture, "EXTRA=1\n");
    capture.settle("dirty .env");
    capture.save_png(&out.join("dirty.png"));

    replay(
        &mut capture,
        "⌘S",
        json!([{ "key": "s", "meta": true }, { "wait_label": "Saved" }]),
    );
    assert_eq!(disk(&control, dotenv), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    capture.settle("saved .env");
    capture.save_png(&out.join("saved.png"));

    control.send(json!({
        "action": "fail",
        "method": "files.writeText",
        "error": support::mock_fault::wire_error("forbidden", "Permission denied: .env is read-only")
    }));
    type_into_focus(&mut capture, "B=2\n");
    replay(
        &mut capture,
        "refused ⌘S",
        json!([
            { "key": "s", "meta": true },
            { "wait_label": "Save failed: Permission denied" }
        ]),
    );
    assert_eq!(disk(&control, dotenv), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    capture.settle("refused save");
    capture.save_png(&out.join("save-failed.png"));

    control.call::<FilesWriteText>(WriteTextParams {
        path: dotenv.into(),
        content: "SYNTHETIC_FLAG=external\n".into(),
        expected: None,
    });
    replay(
        &mut capture,
        "⌘S over an external change",
        json!([
            { "key": "s", "meta": true },
            { "wait_label": "Save failed: File changed" }
        ]),
    );
    assert_eq!(disk(&control, dotenv), "SYNTHETIC_FLAG=external\n");
    capture.settle("conflict");
    capture.save_png(&out.join("conflict.png"));
    capture.save_locators(&out.join("conflict.json"));
}

fn invoke(capture: &mut Capture, command: &str) {
    let window = capture.app().update(|cx| cx.windows()[0]);
    capture
        .app()
        .update_window(window, |_, window, cx| {
            window.dispatch_action(
                Box::new(crate::shortcuts::Invoke {
                    command: command.into(),
                }),
                cx,
            )
        })
        .expect("the capture window is open");
}

#[test]
#[ignore = "off-screen Preview save and last-tab proof; set EXPLORER_CAPTURE_OUT to a scratch directory"]
fn capture_markdown_preview_command_s_and_the_last_file_tab_closing() {
    let out =
        PathBuf::from(std::env::var("EXPLORER_CAPTURE_OUT").expect("capture output")).join("save");
    std::fs::create_dir_all(&out).expect("the proof directory");
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = support::serve("demo");
    let control = support::mock_fault::FaultControl::open(runtime.handle(), &server);
    let notes = "/Users/demo/code/minicode/notes.md";
    control.call::<FilesWriteText>(WriteTextParams {
        path: notes.into(),
        content: "# Notes\n".into(),
        expected: None,
    });
    let (mut capture, _data) = staged_shell(&out, &server, &runtime);
    replay(
        &mut capture,
        "open notes.md and edit its source",
        json!([
            { "click_id": format!("file-row-{notes}") },
            { "wait_id": "file-editor" },
            { "click_id": "markdown-mode-source" }
        ]),
    );
    type_into_focus(&mut capture, "Saved from Preview\n");
    replay(
        &mut capture,
        "⌘S from Preview",
        json!([
            { "click_id": "markdown-mode-preview" },
            { "key": "s", "meta": true },
            { "wait_label": "Saved" }
        ]),
    );
    assert!(disk(&control, notes).starts_with("Saved from Preview\n"));
    capture.settle("Preview saved");
    capture.save_png(&out.join("preview-saved.png"));

    invoke(&mut capture, "Tab: Previous");
    invoke(&mut capture, "Tab: Close");
    capture.settle("only the file tab");
    capture.save_png(&out.join("last-file-tab.png"));
    invoke(&mut capture, "Tab: Close");
    capture.settle("empty workspace");
    capture.save_png(&out.join("last-file-tab-closed.png"));
}

#[test]
#[ignore = "off-screen offline save proof; set EXPLORER_CAPTURE_OUT to a scratch directory"]
fn capture_command_s_while_the_machine_is_offline() {
    let out =
        PathBuf::from(std::env::var("EXPLORER_CAPTURE_OUT").expect("capture output")).join("save");
    std::fs::create_dir_all(&out).expect("the proof directory");
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = support::serve("demo");
    let control = support::mock_fault::FaultControl::open(runtime.handle(), &server);
    let dotenv = "/Users/demo/code/minicode/.env";
    control.call::<FilesWriteText>(WriteTextParams {
        path: dotenv.into(),
        content: "SYNTHETIC_FLAG=off\n".into(),
        expected: None,
    });
    let (mut capture, _data) = staged_shell(&out, &server, &runtime);
    replay(
        &mut capture,
        "open .env from Explorer",
        json!([
            { "click_id": format!("file-row-{dotenv}") },
            { "wait_id": "file-editor" }
        ]),
    );
    control.send(json!({ "action": "drop" }));
    replay(
        &mut capture,
        "the machine goes offline",
        json!([{ "wait_id": "connection-notice" }]),
    );
    type_into_focus(&mut capture, "EXTRA=1\n");
    replay(
        &mut capture,
        "⌘S while offline",
        json!([
            { "key": "s", "meta": true },
            { "wait_label": "Save failed: the machine is offline" }
        ]),
    );
    capture.settle("offline save");
    capture.save_png(&out.join("offline.png"));
    control.send(json!({ "action": "release" }));
    assert_eq!(disk(&control, dotenv), "SYNTHETIC_FLAG=off\n");
}
