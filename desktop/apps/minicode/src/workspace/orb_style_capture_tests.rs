use super::*;
use crate::session_view::scroll_perf_tests::bench;
use minicode_ui::{OrbFamily, orb_family};
use serde_json::json;

const WORKING: usize = 3;

fn working_rail(
    capture: &mut minicode_launch::headless::Capture,
    data: &std::path::Path,
    runtime: &tokio::runtime::Runtime,
) -> gpui::WindowHandle<Workspace> {
    capture.app().update(|cx| {
        crate::settings::runtime::init(data, cx);
        minicode_ui::screenshot::enter_capture_mode(cx);
    });
    let machines = capture.app().new(|_| {
        minicode_connection::machines::Machines::new(
            runtime.handle().clone(),
            crate::app::client_options(),
        )
    });
    let machine = crate::machine::Machine {
        machines,
        id: minicode_connection::machines::MachineId("synthetic".into()),
    };
    let settings = DeviceSettings::load(data);
    let window = capture
        .app()
        .open_window(bench::VIEWPORT, |_, cx| {
            cx.new(|cx| Workspace::new(None, settings, None, None, false, cx))
        })
        .expect("off-screen Workspace");
    bench::settle(capture, window.into());
    let summaries = (0..WORKING)
        .map(|index| {
            json!({"id":format!("w{index}"),"projectId":"p","revision":1,"status":"running","createdAt":1,"updatedAt":2 + index,
            "title":format!("Working {index}"),"harness":"claude","cwd":"/synthetic/orbs","model":"claude:opus","runtimeMode":"supervised"})
        })
        .collect::<Vec<_>>();
    window
        .update(capture.app(), |workspace, window, cx| {
            workspace.machine = Some(machine);
            workspace.environment_id = Some("synthetic".into());
            workspace.shown_connection = ConnectionState::Connected;
            workspace.restore = Restore::Applied;
            workspace.sessions =
                crate::sessions::SessionList::new(vec![crate::sessions::ProjectRef {
                    id: "p".into(),
                    cwd: "/synthetic/orbs".into(),
                    listed: true,
                    look: Default::default(),
                }]);
            workspace
                .sessions
                .apply_snapshot(
                    "p",
                    serde_json::from_value(json!(summaries)).expect("working rows"),
                )
                .expect("synthetic project");
            workspace.refresh_rail(cx);
            for id in ["w0", "w1"] {
                let summary = workspace
                    .sessions
                    .rows()
                    .find(|row| row.id == id)
                    .expect("working session listed")
                    .clone();
                workspace.open(&summary, window, cx);
            }
            cx.notify();
        })
        .expect("seed the working rail");
    bench::settle(capture, window.into());
    window
}

#[test]
#[ignore = "off-screen capture of the rail and tabs in each Orb style; ORB_STYLE_CAPTURE_OUT saves the frames"]
fn capture_orb_styles_in_the_rail_and_tabs() {
    let runtime = minicode_connection::runtime().expect("synthetic runtime");
    let data = tempfile::tempdir().expect("isolated preferences");
    let mut capture = minicode_launch::headless::Capture::new(minicode_ui::IconAssets);
    let window = working_rail(&mut capture, data.path(), &runtime);
    let store = capture.app().update(|cx| {
        cx.global::<crate::settings::runtime::SettingsRuntime>()
            .store
            .clone()
    });
    let page = capture
        .app()
        .new(|cx| crate::settings::appearance::AppearancePage::new(store, cx));
    let out = std::env::var_os("ORB_STYLE_CAPTURE_OUT").map(std::path::PathBuf::from);
    let mut frames = Vec::new();
    for (step, family) in [
        ("dots", OrbFamily::Dots),
        ("rings", OrbFamily::Rings),
        ("lattice", OrbFamily::Lattice),
        ("restored", OrbFamily::Dots),
    ] {
        capture.app().update(|cx| {
            page.update(cx, |page, cx| match step {
                "restored" => page.restore_defaults(cx),
                "dots" => {}
                _ => {
                    page.prefs.orb_style = step.into();
                    page.commit(cx);
                }
            })
        });
        bench::settle(&mut capture, window.into());
        assert_eq!(capture.app().update(|cx| orb_family(cx)), family, "{step}");
        let image = capture
            .app()
            .capture_screenshot(window.into())
            .expect("rail and tabs image");
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).expect("capture folder");
            image
                .save(dir.join(format!("orb-style-{step}.png")))
                .expect("save capture");
        }
        frames.push(image);
    }
    assert!(frames[0] != frames[1], "Rings redraws the orbs");
    assert!(frames[1] != frames[2], "Lattice redraws the orbs");
    assert!(frames[0] == frames[3], "Restore defaults returns to Dots");
}
