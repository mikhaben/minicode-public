use super::*;

#[tokio::test]
async fn an_aliased_service_log_refuses_start_and_serve_before_mutation() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let fixture = ServiceFixture::new();
    let a = fixture.payload("a");
    assert_exit(&fixture.install(&a, &[]), 0);
    assert_exit(&fixture.service(&["stop"]), 0);
    let daemon = fixture.daemon();
    let home = daemon.sandbox().home();
    let private = home.join(".minicode/prod/logs/service.log");
    std::fs::create_dir_all(private.parent().unwrap()).unwrap();
    std::fs::write(&private, b"private stderr sentinel").unwrap();
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o640)).unwrap();
    let log = daemon.data("logs/service.log");
    std::fs::remove_file(&log).unwrap();
    symlink(&private, &log).unwrap();
    let stop = daemon.data("server/stop-request");
    let marker = std::fs::read(&stop).unwrap();
    let starts = daemon.data("server/starts.json");
    let failures = br#"{"failures":2,"firstAt":1,"lastReason":"synthetic failure"}"#;
    std::fs::write(&starts, failures).unwrap();
    let calls = fixture.calls();
    let result = fixture.service(&["start", "--clear-stop"]);
    assert_exit(&result, 2);
    assert!(
        stderr(&result).contains("logs/service.log"),
        "{}",
        stderr(&result)
    );
    let result = daemon
        .command()
        .args(["serve", "--namespace", "prod", "--port", "0", "--data-dir"])
        .arg(daemon.data_dir())
        .output()
        .unwrap();
    assert_exit(&result, 78);
    assert!(
        stderr(&result).contains("logs/service.log"),
        "{}",
        stderr(&result)
    );
    assert_eq!(fixture.calls(), calls);
    assert_eq!(std::fs::read(stop).unwrap(), marker);
    assert_eq!(std::fs::read(starts).unwrap(), failures);
    assert!(!daemon.data("server/boot.json").exists());
    assert!(!daemon.data("server/endpoint.json").exists());
    assert_eq!(std::fs::read(&private).unwrap(), b"private stderr sentinel");
    assert_eq!(
        std::fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn stderr_truncation_refuses_a_service_log_alias_even_with_the_same_open_inode() {
    use std::fs::{self, OpenOptions};
    use std::os::unix::fs::symlink;
    let fixture = Daemon::new(DaemonOptions::default());
    let path = fixture.sandbox().home().join("service.log");
    let alias = fixture.sandbox().home().join("alias.log");
    fs::write(&path, b"preserve this log").unwrap();
    symlink(&path, &alias).unwrap();
    let run = |named: &std::path::Path| {
        let template = fixture.command();
        let stderr = OpenOptions::new().write(true).open(&path).unwrap();
        std::process::Command::new(crate::support::FAKE)
            .env_clear()
            .envs(
                template
                    .get_envs()
                    .filter_map(|(key, val)| val.map(|v| (key, v))),
            )
            .arg("restart-stderr-fixture")
            .arg(named)
            .stderr(stderr)
            .status()
            .unwrap()
    };
    assert_eq!(run(&alias).code(), Some(1));
    assert_eq!(fs::read(&path).unwrap(), b"preserve this log");
    assert!(run(&path).success());
    assert!(fs::read(&path).unwrap().is_empty());
}

#[tokio::test]
async fn a_fresh_systemd_install_bootstraps_a_proven_absent_manager_and_rechecks() {
    let fixture = ServiceFixture::new().with_systemd(true);
    let a = fixture.payload("a");
    let result = fixture.install(&a, &[]);
    assert_exit(&result, 0);
    let calls = fixture.calls();
    let ordered = calls
        .iter()
        .map(|call| {
            (
                call[0].as_str(),
                call[1].as_str(),
                call.get(2).map(String::as_str),
            )
        })
        .collect::<Vec<_>>();
    let first = |probe| ordered.iter().position(|&call| call == probe).unwrap();
    let absence = first(("systemctl", "--system", Some("show")));
    let bootstrap = ordered
        .iter()
        .position(|call| call.0 == "loginctl" && call.1 == "enable-linger")
        .unwrap();
    let ownership = first(("systemctl", "--user", Some("show")));
    let activate = first(("systemctl", "--user", Some("enable")));
    assert!(
        absence < bootstrap && bootstrap < ownership && ownership < activate,
        "{calls:?}"
    );
    assert_eq!(fixture.answering().await, a.id);
}

#[tokio::test]
async fn an_unproved_systemd_manager_absence_never_bootstraps_or_mutates_state() {
    for (flag, cold, reason) in [
        ("fail-user-query", false, "service_tool_failed"),
        ("fail-system-query", true, "service_tool_failed"),
        ("running-user-manager", true, "service_tool_failed"),
        ("loaded-before-install", false, "service_owner_unknown"),
    ] {
        let fixture = ServiceFixture::new().with_systemd(cold);
        let daemon = fixture.daemon();
        let home = daemon.sandbox().home();
        let manager = daemon.sandbox().root().join("service-state");
        if flag == "loaded-before-install" {
            std::fs::write(manager.join("state.json"), br#"{"loaded":true}"#).unwrap();
        } else {
            std::fs::write(manager.join(flag), b"").unwrap();
        }
        let a = fixture.payload("a");
        let refused = fixture.install_with(&a, &["--clear-stop", "--interrupt-work"], &[]);
        assert_exit(&refused, 1);
        assert_eq!(
            wire_error(&refused)["reason"],
            reason,
            "{flag}: {}",
            message(&refused)
        );
        let calls = fixture.calls();
        assert!(!calls.is_empty());
        assert!(
            calls
                .iter()
                .all(|call| call[0] == "systemctl" && call[2] == "show"),
            "{flag}: {calls:?}"
        );
        assert!(
            !home.join(".minicode-public/service.lock").exists(),
            "{flag}"
        );
        assert!(!daemon.data_dir().exists(), "{flag}");
        assert!(
            !home
                .join(".config/systemd/user/minicode-public-host.service")
                .exists(),
            "{flag}"
        );
    }
}

#[tokio::test]
async fn a_job_that_appears_during_systemd_bootstrap_is_never_activated_or_unloaded() {
    let fixture = ServiceFixture::new().with_systemd(true);
    let daemon = fixture.daemon();
    let state = daemon.sandbox().root().join("service-state");
    std::fs::write(state.join("loaded-after-linger"), b"").unwrap();
    let a = fixture.payload("a");
    let refused = fixture.install(&a, &[]);
    assert_exit(&refused, 1);
    let calls = fixture.calls();
    assert!(
        calls.iter().any(|call| call[1] == "enable-linger"),
        "{calls:?}"
    );
    assert_untouched(&calls);
    assert_eq!(wire_error(&refused)["reason"], "service_owner_unknown");
    let home = daemon.sandbox().home();
    assert!(
        !home
            .join(".config/systemd/user/minicode-public-host.service")
            .exists()
    );
    assert!(!daemon.data("runtime").exists());
    assert!(!daemon.data("server/endpoint.json").exists());
}

#[tokio::test]
async fn a_foreign_executable_at_a_public_service_destination_is_never_managed() {
    use minicode_platform::payload::HOST_FILE;
    use minicode_platform::service::{ServiceHost, ServiceSpec};
    for kind in ["bundle", "wrapper", "alternate"] {
        let fixture = ServiceFixture::new();
        let target = native_target().unwrap().name;
        let home = fixture.daemon().sandbox().home();
        let data = fixture.daemon().data_dir();
        let launcher = data.join("bin").join(HOST_FILE);
        let runtime = data.join("current").join(target);
        let direct = bundle_executable(&runtime);
        let bare = runtime.join(HOST_FILE);
        minicode_platform::fs::ensure_private_dir(launcher.parent().unwrap()).unwrap();
        minicode_platform::fs::ensure_private_dir(direct.parent().unwrap()).unwrap();
        let script = |member: &str| {
            format!(
                "#!/bin/sh\nset -eu\nBASE=$(CDPATH= cd -- \"$(dirname -- \"$0\")/..\" && pwd)\nexec \"$BASE/current/{target}/{member}\" \"$@\"\n"
            )
        };
        let foreign = b"synthetic foreign program";
        let program = match kind {
            "bundle" => {
                std::fs::write(&direct, foreign).unwrap();
                direct.clone()
            }
            "wrapper" => {
                std::fs::write(&launcher, script(HOST_FILE)).unwrap();
                std::fs::write(&bare, foreign).unwrap();
                launcher.clone()
            }
            _ => {
                std::fs::write(&launcher, script(HOST_FILE)).unwrap();
                std::fs::write(&bare, foreign).unwrap();
                std::fs::hard_link(crate::support::HOST, &direct).unwrap();
                direct.clone()
            }
        };
        let unit = fixture.unit_file();
        std::fs::create_dir_all(unit.parent().unwrap()).unwrap();
        let manager = ServiceHost::new(
            home.to_owned(),
            minicode_platform::fs::current_uid(),
            "fixture".into(),
        );
        let registration = manager.render(&ServiceSpec {
            data_dir: data.clone(),
            port: 0,
            program,
            path_env: "/usr/bin:/bin".into(),
        });
        std::fs::write(&unit, &registration).unwrap();
        let a = fixture.payload("a");
        let result =
            fixture.install_with(&a, &["--replace-other-generation", "--interrupt-work"], &[]);
        assert_exit(&result, 1);
        assert_eq!(
            wire_error(&result)["reason"],
            "service_owner_unknown",
            "{kind}"
        );
        assert!(
            message(&result).contains("is not a Minicode Public daemon executable"),
            "{kind}: {}",
            message(&result)
        );
        assert_eq!(std::fs::read_to_string(&unit).unwrap(), registration);
        assert_eq!(
            std::fs::read(if kind == "bundle" { &direct } else { &bare }).unwrap(),
            foreign
        );
        assert!(!home.join(".minicode-public/service.lock").exists());
        assert!(!data.join("runtime").exists());
        assert!(fixture.calls().is_empty());
    }
}

#[tokio::test]
async fn a_missing_unit_does_not_authorize_mutating_an_unknown_loaded_job() {
    let fixture = ServiceFixture::new();
    let a = fixture.payload("a");
    assert_exit(&fixture.install(&a, &[]), 0);
    assert_exit(&fixture.service(&["stop"]), 0);
    std::fs::remove_file(fixture.unit_file()).unwrap();
    let manager = fixture
        .daemon()
        .sandbox()
        .root()
        .join("service-state/state.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&manager).unwrap()).unwrap();
    state["loaded"] = json!(true);
    let loaded = serde_json::to_vec(&state).unwrap();
    std::fs::write(&manager, &loaded).unwrap();
    let stop = fixture.daemon().data("server/stop-request");
    let marker = std::fs::read(&stop).unwrap();
    let service_lock = fixture
        .daemon()
        .sandbox()
        .home()
        .join(".minicode-public/service.lock");
    std::fs::remove_file(&service_lock).unwrap();
    let calls = fixture.calls().len();
    for refused in [
        fixture.service(&["start", "--clear-stop"]),
        fixture.install_with(&a, &["--clear-stop", "--replace-other-generation"], &[]),
    ] {
        assert_exit(&refused, 1);
        assert_eq!(wire_error(&refused)["reason"], "service_owner_unknown");
    }
    assert_eq!(std::fs::read(&stop).unwrap(), marker);
    assert_eq!(std::fs::read(&manager).unwrap(), loaded);
    assert!(!fixture.unit_file().exists());
    assert!(!service_lock.exists());
    assert_untouched(&fixture.calls()[calls..]);
    let calls = &fixture.calls()[calls..];
    assert!(!calls.is_empty());
    assert!(calls.iter().all(
        |call| call.starts_with(&["launchctl".into(), "print".into()])
            || call.starts_with(&["systemctl".into(), "--user".into(), "show".into()])
    ));
}

#[tokio::test]
async fn a_foreign_public_registration_refuses_replace_and_interrupt_before_effects() {
    let fixture = ServiceFixture::new();
    let unit = fixture.unit_file();
    std::fs::create_dir_all(unit.parent().unwrap()).unwrap();
    let home = fixture.daemon().sandbox().home();
    let private_program = home.join(".minicode/prod/bin/minicode-host");
    let spec = minicode_platform::service::ServiceSpec {
        data_dir: fixture.daemon().data_dir(),
        port: 0,
        program: private_program,
        path_env: "/usr/bin:/bin".into(),
    };
    let manager = minicode_platform::service::ServiceHost::new(
        home.to_owned(),
        minicode_platform::fs::current_uid(),
        "fixture".into(),
    );
    let foreign = manager.render(&spec);
    std::fs::write(&unit, &foreign).unwrap();
    let build = fixture.payload("a");
    let result = fixture.install_with(
        &build,
        &[
            "--replace-other-generation",
            "--interrupt-work",
            "--clear-stop",
        ],
        &[],
    );
    assert_exit(&result, 1);
    assert_eq!(wire_error(&result)["reason"], "service_owner_unknown");
    assert_eq!(std::fs::read_to_string(unit).unwrap(), foreign);
    assert!(fixture.calls().is_empty());
    assert!(!home.join(".minicode-public/service.lock").exists());
    assert!(!fixture.daemon().data("runtime").exists());

    let program = fixture.daemon().data("bin/minicode-public-host");
    minicode_platform::fs::ensure_private_dir(program.parent().unwrap()).unwrap();
    let copied_private_launcher =
        "#!/bin/sh\nexec '${HOME}/.minicode/prod/bin/minicode-host' \"$@\"\n";
    std::fs::write(&program, copied_private_launcher).unwrap();
    let foreign = manager.render(&minicode_platform::service::ServiceSpec {
        program: program.clone(),
        ..spec
    });
    std::fs::write(fixture.unit_file(), &foreign).unwrap();
    let result = fixture.install_with(
        &build,
        &[
            "--replace-other-generation",
            "--interrupt-work",
            "--clear-stop",
        ],
        &[],
    );
    assert_exit(&result, 1);
    assert_eq!(wire_error(&result)["reason"], "service_owner_unknown");
    assert_eq!(
        std::fs::read_to_string(program).unwrap(),
        copied_private_launcher
    );
    assert_eq!(
        std::fs::read_to_string(fixture.unit_file()).unwrap(),
        foreign
    );
    assert!(fixture.calls().is_empty());
    assert!(!home.join(".minicode-public/service.lock").exists());
    assert!(!fixture.daemon().data("runtime").exists());
}

#[tokio::test]
async fn a_running_public_port_is_not_changed_and_a_stopped_same_build_reconfigures() {
    use crate::transport::auth::{device_raw, redeem_public_code, token_ticket};
    use minicode_protocol::auth::{AuthPairingCreate, PairingCreateParams};
    use minicode_protocol::{AppId, ClientFrame, ClientKind, ServerFrame};
    async fn phone_connect(port: u16, app: AppId, paired: &minicode_protocol::auth::PairResponse) {
        let ticket = token_ticket(port, &paired.device_token).await;
        let mut raw = device_raw(port, &ticket.ticket, None).await;
        let ClientFrame::Hello(mut hello) = crate::transport::hello(app.as_str()) else {
            unreachable!()
        };
        hello.client.kind = ClientKind::Mobile;
        hello.client.app = Some(app);
        raw.send(&ClientFrame::Hello(hello)).await;
        let ServerFrame::Welcome(welcome) = raw.frame().await else {
            panic!("the saved public phone did not reconnect");
        };
        assert_eq!(welcome.environment_id, paired.environment_id);
        assert!(welcome.device.is_some());
        raw.ws.close(None).await.unwrap();
    }
    fn unused_port() -> String {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!matches!(port, 3784 | 3785));
        port.to_string()
    }
    let fixture = ServiceFixture::new();
    let a = fixture.payload("a");
    assert_exit(&fixture.install(&a, &[]), 0);
    let ephemeral = fixture.daemon().endpoint().port;
    assert_ne!(ephemeral, 0);
    let request = std::env::var("MINICODE_TEST_PUBLIC_PAIRING_PARAMS")
        .unwrap_or_else(|_| r#"{"base":"https://synthetic.invalid"}"#.into());
    let params = || serde_json::from_str::<PairingCreateParams>(&request).unwrap();
    let client = fixture.daemon().connect().await;
    let minicode_client::CallError::Server(error) = client
        .call::<AuthPairingCreate>(params())
        .await
        .unwrap_err()
    else {
        panic!("pairing must refuse ephemeral public registration");
    };
    assert_eq!(
        error.reason.as_deref(),
        Some("pairing_stable_port_required")
    );
    drop(client);
    let stable = unused_port();
    let before = std::fs::read(fixture.unit_file()).unwrap();
    let calls = fixture.calls().len();
    let result = fixture.install_with(&a, &["--port", &stable, "--clear-stop"], &[]);
    assert_exit(&result, 1);
    assert_eq!(wire_error(&result)["reason"], "service_port_in_use");
    assert_eq!(fixture.calls().len(), calls);
    assert_eq!(std::fs::read(fixture.unit_file()).unwrap(), before);
    assert_eq!(fixture.daemon().endpoint().port, ephemeral);

    assert_exit(&fixture.service(&["stop"]), 0);
    let held = fixture.install_with(&a, &["--port", &stable], &[]);
    assert_exit(&held, 1);
    assert_eq!(wire_error(&held)["reason"], "stopped");
    assert!(fixture.daemon().data("server/stop-request").exists());
    assert_exit(
        &fixture.install_with(&a, &["--port", &stable, "--clear-stop"], &[]),
        0,
    );
    assert_eq!(fixture.daemon().endpoint().port.to_string(), stable);
    let stable_port = stable.parse::<u16>().unwrap();
    let mut paired = vec![];
    for app in [AppId::MINICODE, AppId::new("minibot")] {
        let client = fixture.daemon().connect().await;
        let created = client.call::<AuthPairingCreate>(params()).await.unwrap();
        assert!(
            created
                .link
                .starts_with("https://synthetic.invalid/pair-public#code=")
        );
        let phone = redeem_public_code(
            stable_port,
            &created.code,
            &uuid::Uuid::new_v4().simple().to_string(),
            app.as_str(),
        )
        .await;
        let devices = client
            .call::<minicode_protocol::auth::AuthDevicesList>(
                minicode_protocol::backend::NoParams {},
            )
            .await
            .unwrap();
        assert!(
            devices
                .devices
                .iter()
                .any(|device| device.device_id == phone.device_id && device.app == app)
        );
        phone_connect(stable_port, app, &phone).await;
        paired.push((app, phone));
    }

    let b = fixture.payload("b");
    let failed = fixture.install(&b, &[("MINICODE_TEST_FAIL_SERVE_BUILD", &b.id)]);
    assert_exit(&failed, 1);
    assert_eq!(fixture.answering().await, a.id);
    assert_eq!(fixture.daemon().endpoint().port.to_string(), stable);
    assert_exit(&fixture.service(&["restart"]), 0);
    assert_eq!(fixture.daemon().endpoint().port.to_string(), stable);
    for (app, phone) in paired {
        phone_connect(stable_port, app, &phone).await;
    }
}
