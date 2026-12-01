#[path = "../../../crates/connection/tests/support/mod.rs"]
mod support;

use std::sync::Arc;

use futures::StreamExt;
use gpui::{AppContext, Entity, Modifiers, TestAppContext, VisualContext, VisualTestContext};
use minibot_native::machine_tools::{Connectors, Read, Skills};
use minibot_native::settings::permissions::Permissions;
use minibot_native::settings::session::SettingsSession;
use minibot_native::settings::{Page, Settings};
use minicode_connection::link::{
    ConnectInfoSource, ConnectRefusal, InfoError, InfoFuture, RefusalReason,
};
use minicode_connection::machines::{MachineId, Machines};
use minicode_connection::minicode_protocol::AppId;
use minicode_connection::minicode_protocol::backend::BackendPermissionsGet;
use minicode_theme::MiniMode;

struct StoppedPrimary;

impl ConnectInfoSource for StoppedPrimary {
    fn connect_info(&self) -> InfoFuture {
        Box::pin(async {
            Err(InfoError::Refused(ConnectRefusal {
                reason: RefusalReason::Stopped,
                message: "Synthetic primary stopped".into(),
            }))
        })
    }
}

fn wait<T: 'static>(cx: &mut TestAppContext, entity: &Entity<T>, ready: impl Fn(&T) -> bool) {
    let mut changed = cx.notifications(entity);
    cx.foreground_executor().clone().block_test(async {
        loop {
            if entity.read_with(cx, |value, _| ready(value)) {
                return;
            }
            changed.next().await.expect("the page remains mounted");
        }
    });
}

struct Fixture {
    _runtime: tokio::runtime::Runtime,
    _server: support::MockServer,
    machines: Entity<Machines>,
    sent: Arc<support::flow::Sent>,
}

impl Fixture {
    fn call<M: minicode_connection::minicode_protocol::Method>(
        &self,
        cx: &mut VisualTestContext,
        params: M::Params,
    ) -> M::Result {
        let task = self.machines.read_with(cx, |machines, cx| {
            machines.request::<M>(&MachineId("atlas".into()), params, cx)
        });
        cx.foreground_executor()
            .block_test(task)
            .expect("synthetic request")
    }

    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| cx.set_global(minicode_theme::minibot_tokens(MiniMode::Day)));
        let runtime = minicode_connection::runtime().expect("connection runtime");
        let server = support::serve_minibot("home");
        let (options, sent) = support::flow::observed(support::options());
        let machines = cx.new(|_| {
            Machines::new(
                runtime.handle().clone(),
                minicode_connection::minicode_client::ClientOptions {
                    app: Some(AppId::new("minibot")),
                    ..options
                },
            )
        });
        machines.update(cx, |machines, cx| {
            machines.connect(MachineId::local(), Arc::new(StoppedPrimary), cx);
            machines.connect_url(MachineId("atlas".into()), &server.url, &server.ticket, cx);
        });
        Self {
            _runtime: runtime,
            _server: server,
            machines,
            sent,
        }
    }

    fn session(
        &self,
        root: &std::path::Path,
        page: Page,
        cx: &mut gpui::Context<SettingsSession>,
    ) -> SettingsSession {
        SettingsSession::new(
            self.machines.clone(),
            MachineId("atlas".into()),
            "Atlas".into(),
            false,
            root,
            page,
            cx,
        )
    }
}

#[gpui::test]
fn connectors_read_and_refresh_the_selected_machines_home_not_the_primary(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated device");
    let (session, cx) =
        cx.add_window_view(|_, cx| fixture.session(root.path(), Page::Connectors, cx));
    let connectors = session.read_with(cx, |session, cx| {
        session.settings.read(cx).pages[&Page::Connectors]
            .clone()
            .downcast::<Connectors>()
            .expect("the live connectors page")
    });
    wait(cx, &connectors, |page| !matches!(page.read, Read::Loading));
    connectors.read_with(cx, |page, _| {
        let Read::Ready(servers) = &page.read else {
            panic!("the selected machine must answer, not the stopped primary");
        };
        assert!(!servers.servers.is_empty());
        assert_eq!(page.machine_name, "Atlas");
    });
    cx.run_until_parked();
    let refresh = cx
        .debug_bounds("refresh-connectors")
        .expect("rendered Refresh action");
    cx.simulate_click(refresh.center(), Modifiers::none());
    wait(cx, &connectors, |page| !page.refreshing);
    connectors.read_with(cx, |page, _| assert!(page.refresh_error.is_none()));
    let frames: Vec<serde_json::Value> = fixture
        .sent
        .frames
        .lock()
        .expect("sent frames")
        .iter()
        .filter_map(|frame| serde_json::from_str(frame).ok())
        .filter(|frame: &serde_json::Value| frame["method"] == "mcp.refresh")
        .collect();
    assert_eq!(
        frames.len(),
        1,
        "the rendered Refresh action sends one request"
    );
    assert!(
        frames[0]["params"]["cwd"]
            .as_str()
            .expect("home cwd")
            .ends_with("/.minicode-host/minibot")
    );
}

#[gpui::test]
fn skills_keep_the_selected_machines_last_list_when_it_disconnects(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated device");
    let (session, cx) = cx.add_window_view(|_, cx| fixture.session(root.path(), Page::Skills, cx));
    let skills = session.read_with(cx, |session, cx| {
        session.settings.read(cx).pages[&Page::Skills]
            .clone()
            .downcast::<Skills>()
            .expect("the live skills page")
    });
    wait(cx, &skills, |page| !matches!(page.read, Read::Loading));
    let names = skills.read_with(cx, |page, _| {
        let Read::Ready(list) = &page.read else {
            panic!("the selected machine must answer, not the stopped primary");
        };
        assert_eq!(page.machine_name, "Atlas");
        list.skills
            .iter()
            .map(|skill| skill.name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        names,
        ["review", "test"],
        "unscoped skills omit project-only skills"
    );
    fixture.machines.update(cx, |machines, cx| {
        machines.disconnect(&MachineId("atlas".into()), cx);
    });
    wait(cx, &skills, |page| !page.online);
    skills.read_with(cx, |page, _| {
        let list = match &page.read {
            Read::Ready(list)
            | Read::Failed {
                last: Some(list), ..
            } => list,
            _ => panic!("disconnecting must retain the last list"),
        };
        assert_eq!(
            list.skills
                .iter()
                .map(|skill| skill.name.clone())
                .collect::<Vec<_>>(),
            names
        );
    });
}

#[gpui::test]
fn permissions_report_the_selected_remote_machine_without_a_local_os_opener(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated device");
    let (session, cx) =
        cx.add_window_view(|_, cx| fixture.session(root.path(), Page::Permissions, cx));
    let permissions: Entity<Permissions> =
        session.read_with(cx, |session, _| session.permissions.clone());
    wait(cx, &permissions, |page| page.report.is_some());
    let request = fixture.machines.read_with(cx, |machines, cx| {
        machines.request::<BackendPermissionsGet>(
            &MachineId("atlas".into()),
            Default::default(),
            cx,
        )
    });
    let expected = cx
        .foreground_executor()
        .block_test(request)
        .expect("selected machine report");
    permissions.read_with(cx, |page, _| {
        assert_eq!(page.report.as_ref().expect("remote report"), &expected);
        assert_eq!(page.machine_name, "Atlas");
        assert!(!page.local);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("open-full-disk-access").is_none());
}

fn preview_boundary(cx: &mut TestAppContext, page: Page) {
    let root = tempfile::tempdir().expect("isolated device");
    cx.update(|cx| cx.set_global(minicode_theme::minibot_tokens(MiniMode::Day)));
    let (settings, cx) = cx.add_window_view(|_, _| {
        let mut settings = Settings::new(root.path(), Page::Appearance);
        settings.machine = Some("atlas".into());
        settings.machine_name = "Atlas".into();
        settings
    });
    let locator = match page {
        Page::Memory => "settings-nav-Memory",
        Page::Approvals => "settings-nav-Approvals",
        _ => panic!("only preview pages use this fixture"),
    };
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(locator).is_none(),
        "preview-only page must stay out of live settings"
    );
    settings.update(cx, |settings, cx| {
        settings.synthetic = true;
        cx.notify();
    });
    cx.run_until_parked();
    let route = cx.debug_bounds(locator).expect("synthetic preview route");
    cx.simulate_click(route.center(), Modifiers::none());
    settings.read_with(cx, |settings, _| {
        assert_eq!(settings.page, page);
        assert_eq!(settings.machine.as_deref(), Some("atlas"));
    });
}

#[gpui::test]
fn memory_is_a_synthetic_only_preview_scoped_to_the_selected_machine(cx: &mut TestAppContext) {
    preview_boundary(cx, Page::Memory);
}

#[gpui::test]
fn approvals_are_a_synthetic_only_preview_scoped_to_the_selected_machine(cx: &mut TestAppContext) {
    preview_boundary(cx, Page::Approvals);
}

#[gpui::test]
fn skills_try_again_reopens_a_failed_topic_without_replacing_settings(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated device");
    let (_shell, cx) = cx.add_window_view(|_, _| Settings::new(root.path(), Page::Appearance));
    wait(cx, &fixture.machines, |machines| {
        matches!(
            machines.status(&MachineId("atlas".into())),
            Some(minicode_connection::link::MachineStatus::Open { .. })
        )
    });
    fixture.call::<support::mock_fault::MockFault>(cx, serde_json::json!({"action":"fail","topic":"skills","error": support::mock_fault::wire_error("internal","Synthetic skills read failed")}));
    let session = cx.replace_root_view(|_, cx| fixture.session(root.path(), Page::Skills, cx));
    let skills = session.read_with(cx, |session, cx| {
        session.settings.read(cx).pages[&Page::Skills]
            .clone()
            .downcast::<Skills>()
            .expect("Skills page")
    });
    wait(cx, &skills, |skills| {
        matches!(skills.read, Read::Failed { .. })
    });
    cx.run_until_parked();
    let retry = cx
        .debug_bounds("retry-skills")
        .expect("Try again after a failed skills read");
    cx.simulate_click(retry.center(), Modifiers::none());
    wait(cx, &skills, |skills| matches!(skills.read, Read::Ready(_)));
}

#[gpui::test]
fn connectors_try_again_reopens_a_failed_home_topic(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let root = tempfile::tempdir().expect("isolated device");
    let (_shell, cx) = cx.add_window_view(|_, _| Settings::new(root.path(), Page::Appearance));
    wait(cx, &fixture.machines, |machines| {
        matches!(
            machines.status(&MachineId("atlas".into())),
            Some(minicode_connection::link::MachineStatus::Open { .. })
        )
    });
    fixture.call::<support::mock_fault::MockFault>(cx, serde_json::json!({"action":"fail","topic":"mcp","error": support::mock_fault::wire_error("internal","Synthetic connector read failed")}));
    let session = cx.replace_root_view(|_, cx| fixture.session(root.path(), Page::Connectors, cx));
    let connectors = session.read_with(cx, |session, cx| {
        session.settings.read(cx).pages[&Page::Connectors]
            .clone()
            .downcast::<Connectors>()
            .expect("Connectors page")
    });
    wait(cx, &connectors, |page| {
        matches!(page.read, Read::Failed { .. })
    });
    cx.run_until_parked();
    let retry = cx
        .debug_bounds("retry-connectors")
        .expect("Try again after a failed connector read");
    cx.simulate_click(retry.center(), Modifiers::none());
    wait(cx, &connectors, |page| matches!(page.read, Read::Ready(_)));
}
