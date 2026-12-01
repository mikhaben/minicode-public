use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

mod pair;
mod push;

use minicode_host::internals::cli::{parse_namespace, resolve};
use minicode_protocol::Namespace;
use serde_json::json;

use super::{assert_exit, json_line, stderr, stdout};
use crate::support::daemon::{Daemon, DaemonOptions};

#[test]
fn version_names_the_build() {
    let daemon = Daemon::new(DaemonOptions::default());
    let output = daemon.command().arg("--version").output().unwrap();
    assert_exit(&output, 0);
    assert_eq!(
        stdout(&output),
        format!("minicode-public-host {} (dev)\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn usage_errors_exit_2() {
    let daemon = Daemon::new(DaemonOptions::default());
    assert_exit(&daemon.cli(&["no-such-command"]), 2);
    assert_exit(&daemon.cli(&["api"]), 2);

    let service = daemon.cli(&["service", "install"]);
    assert_exit(&service, 2);
    assert!(
        stderr(&service).contains("dev namespace never installs a service"),
        "{}",
        stderr(&service)
    );

    let output = daemon
        .command()
        .env("MINICODE_NAMESPACE", "staging")
        .arg("status")
        .output()
        .unwrap();
    assert_exit(&output, 2);
    assert!(
        stderr(&output).contains("invalid namespace staging; use prod or dev"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn the_namespace_flag_beats_the_environment() {
    let daemon = Daemon::new(DaemonOptions::default());
    let data = daemon.data_dir();
    let status = |namespace_env: Option<&str>, flag: Option<&str>| {
        let mut command = daemon.command();
        if let Some(namespace) = namespace_env {
            command.env("MINICODE_NAMESPACE", namespace);
        }
        command.arg("status").arg("--data-dir").arg(&data);
        if let Some(namespace) = flag {
            command.args(["--namespace", namespace]);
        }
        let output = command.output().unwrap();
        assert_exit(&output, 0);
        json_line(&output)
    };
    assert_eq!(
        status(Some("dev"), None),
        json!({ "running": false, "namespace": "dev" })
    );
    assert_eq!(status(Some("dev"), Some("prod"))["namespace"], "prod");
    assert_eq!(status(None, None)["namespace"], "prod");
}

#[test]
fn dev_refuses_prod_data_dir() {
    let daemon = Daemon::new(DaemonOptions::default());
    let prod = daemon.sandbox().home().join(".minicode-public/prod");
    let output = daemon
        .command()
        .args(["serve", "--namespace", "dev", "--data-dir"])
        .arg(prod.join("child"))
        .output()
        .unwrap();
    assert_exit(&output, 78);
    assert!(
        stderr(&output).contains("dev namespace refuses prod data directory"),
        "{}",
        stderr(&output)
    );
    assert!(!prod.exists(), "the refused serve created prod's folder");

    let output = daemon
        .command()
        .args(["status", "--namespace", "dev", "--data-dir"])
        .arg(prod.join("child"))
        .output()
        .unwrap();
    assert_exit(&output, 2);
    assert!(
        stderr(&output).contains("dev namespace refuses prod data directory"),
        "{}",
        stderr(&output)
    );
    assert!(!prod.exists(), "the refused command created prod's folder");
}

#[test]
fn a_database_of_the_other_namespace_is_refused() {
    let mut daemon = Daemon::start(DaemonOptions::default());
    daemon.stop();
    let output = daemon
        .command()
        .args(["serve", "--namespace", "prod", "--port", "0", "--data-dir"])
        .arg(daemon.data_dir())
        .output()
        .unwrap();
    assert_exit(&output, 78);
    assert!(
        stderr(&output).contains("the database belongs to namespace dev"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_mode_refuses_a_data_dir_outside_the_root_and_the_real_ports() {
    let daemon = Daemon::new(DaemonOptions::default());
    let outside = std::env::temp_dir().join(format!("mc-outside-{}", uuid::Uuid::new_v4()));
    let output = daemon
        .command()
        .args(["status", "--namespace", "dev", "--data-dir"])
        .arg(&outside)
        .output()
        .unwrap();
    assert_exit(&output, 2);
    assert!(
        stderr(&output).contains("is outside the test root"),
        "{}",
        stderr(&output)
    );
    assert!(!outside.exists());

    let output = daemon
        .command()
        .args([
            "serve",
            "--namespace",
            "dev",
            "--port",
            "3785",
            "--data-dir",
        ])
        .arg(daemon.data_dir())
        .output()
        .unwrap();
    assert_exit(&output, 78);
    assert!(
        stderr(&output).contains("Minicode Public refuses private daemon port 3785"),
        "{}",
        stderr(&output)
    );
}

fn refused(namespace: Namespace, dir: Option<&Path>, port: Option<u16>, home: &Path) -> String {
    resolve(namespace, dir, port, Some(home), true).unwrap_err()
}

#[test]
fn each_namespace_has_its_own_defaults_and_overrides_stay_isolated() {
    let home = Path::new("/home/user");
    let prod = resolve(Namespace::Prod, None, None, Some(home), true).unwrap();
    assert_eq!(
        (prod.data.root(), prod.port),
        (Path::new("/home/user/.minicode-public/prod"), 0)
    );
    let dev = resolve(Namespace::Dev, None, None, Some(home), true).unwrap();
    assert_eq!(
        (dev.data.root(), dev.port),
        (Path::new("/home/user/.minicode-public/dev"), 0)
    );
    let custom = resolve(
        Namespace::Dev,
        Some(Path::new("/srv/fixture")),
        Some(4000),
        Some(home),
        true,
    )
    .unwrap();
    assert_eq!(
        (custom.data.root(), custom.port),
        (Path::new("/srv/fixture"), 4000)
    );
    assert_eq!(
        parse_namespace("other").unwrap_err(),
        "invalid namespace other; use prod or dev"
    );
}

#[test]
fn dev_refuses_prod_data_however_it_is_named_and_prod_port() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let prod = home.join(".minicode-public/prod");
    std::fs::create_dir_all(&prod).unwrap();
    std::os::unix::fs::symlink(&prod, home.join("alias")).unwrap();
    for dir in [
        prod.clone(),
        prod.join("child"),
        home.join(".minicode-public/dev").join("..").join("prod"),
        home.join("alias").join("new"),
    ] {
        let message = refused(Namespace::Dev, Some(&dir), None, home);
        assert!(
            message.starts_with("dev namespace refuses prod data directory"),
            "{dir:?}: {message}"
        );
    }
    assert_eq!(
        refused(Namespace::Dev, None, Some(3784), home),
        "Minicode Public refuses private daemon port 3784; choose a different port or use --port 0"
    );
    assert!(
        resolve(
            Namespace::Dev,
            Some(&home.join(".minicode-public/prod2")),
            None,
            Some(home),
            true
        )
        .is_ok()
    );
    assert!(resolve(Namespace::Prod, Some(&prod), Some(0), Some(home), true).is_ok());
}

#[test]
fn both_namespaces_refuse_a_data_dir_that_holds_the_shared_root_or_its_worktrees() {
    let home = Path::new("/home/user");
    for namespace in [Namespace::Prod, Namespace::Dev] {
        for dir in [home.join(".minicode-public"), home.to_path_buf()] {
            let message = refused(namespace, Some(&dir), None, home);
            assert!(
                message.contains("which both namespaces share"),
                "{namespace:?} {dir:?}: {message}"
            );
        }
        let message = refused(
            namespace,
            Some(&home.join(".minicode-public/worktrees/app")),
            None,
            home,
        );
        assert!(
            message.contains("is inside the worktrees folder"),
            "{namespace:?}: {message}"
        );
        assert!(
            resolve(
                namespace,
                Some(&home.join(".minicode-public/other")),
                Some(0),
                Some(home),
                true
            )
            .is_ok()
        );
    }
}

#[test]
fn a_linked_or_differently_cased_worktrees_folder_still_refuses() {
    let daemon = Daemon::new(DaemonOptions::default());
    let home = daemon.sandbox().home();
    let status = |namespace: &str, dir: &Path| {
        daemon
            .command()
            .args(["status", "--namespace", namespace, "--data-dir"])
            .arg(dir)
            .output()
            .unwrap()
    };

    assert!(!home.join(".minicode-public").exists());
    let probe = home.join("case-probe");
    std::fs::write(&probe, b"").unwrap();
    let case_insensitive = home.join("CASE-PROBE").exists();
    let worktrees = home.join(".minicode-public/worktrees");
    std::fs::create_dir_all(&worktrees).unwrap();
    let cased = home.join(".minicode-public/WORKTREES/app");
    let output = status("prod", &cased);
    if case_insensitive {
        assert_exit(&output, 2);
        assert!(
            stderr(&output).contains("is inside the worktrees folder"),
            "{}",
            stderr(&output)
        );
    } else {
        assert_exit(&output, 0);
    }

    let target = home.join("trees");
    std::fs::create_dir(&target).unwrap();
    std::fs::remove_dir(&worktrees).unwrap();
    symlink(&target, &worktrees).unwrap();
    for namespace in ["prod", "dev"] {
        for dir in [
            home.join(".minicode-public/worktrees/app"),
            target.join("app"),
            target.join("missing").join("deeper"),
        ] {
            let output = status(namespace, &dir);
            assert_exit(&output, 2);
            assert!(
                stderr(&output).contains("is inside the worktrees folder"),
                "{namespace} {dir:?}: {}",
                stderr(&output)
            );
        }
    }
}

#[test]
fn start_hold_and_serve_refuse_private_aliases_and_foreign_or_ambiguous_sqlite_before_effects() {
    let daemon = Daemon::new(DaemonOptions::default());
    let home = daemon.sandbox().home();
    let private = home.join(".minicode");
    let alias = home.join("alias");
    std::fs::create_dir(&private).unwrap();
    symlink(&private, &alias).unwrap();
    let relocated = home.join("relocated");
    let ambiguous = home.join("ambiguous");
    for (data, app_id) in [(&relocated, Some(0x4D43_4F44)), (&ambiguous, None)] {
        let db_dir = data.join("db");
        let server = data.join("server");
        for folder in [data.clone(), db_dir.clone(), server.clone()] {
            std::fs::create_dir(&folder).unwrap();
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let db = db_dir.join("host.db");
        if let Some(id) = app_id {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.pragma_update(None, "application_id", id).unwrap();
        } else {
            std::fs::write(&db, b"").unwrap();
            std::fs::write(db_dir.join("host.db-wal"), b"unclassified WAL").unwrap();
        }
        std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::write(server.join("stop-request"), b"existing stop").unwrap();
        std::fs::write(server.join("endpoint.json"), b"existing endpoint").unwrap();
    }
    let snapshot = |path: &Path| {
        [
            path.join("db/host.db"),
            path.join("db/host.db-wal"),
            path.join("server/stop-request"),
            path.join("server/endpoint.json"),
        ]
        .map(|file| {
            std::fs::read(&file)
                .ok()
                .map(|bytes| (bytes, std::fs::metadata(file).unwrap().permissions().mode()))
        })
    };
    let before = [snapshot(&relocated), snapshot(&ambiguous)];
    for (path, message) in [
        (alias.join("new"), "overlaps the private Minicode state"),
        (relocated.clone(), "0x4d434f44"),
        (ambiguous.clone(), "unclassified write-ahead log"),
    ] {
        for args in [
            &["start", "--clear-stop"][..],
            &["stop", "--hold"],
            &["serve"],
        ] {
            let result = daemon
                .command()
                .args(args)
                .arg("--data-dir")
                .arg(&path)
                .output()
                .unwrap();
            assert!(!result.status.success(), "{args:?}: {}", stdout(&result));
            assert!(
                stderr(&result).contains(message),
                "{args:?}: {}",
                stderr(&result)
            );
        }
    }
    assert_eq!([snapshot(&relocated), snapshot(&ambiguous)], before);
    assert_eq!(std::fs::read_dir(&private).unwrap().count(), 0);
    assert!(!home.join(".minicode-public/worktrees").exists());
    for data in [&relocated, &ambiguous] {
        assert_eq!(std::fs::read_dir(data.join("server")).unwrap().count(), 2);
        assert!(!data.join("logs").exists());
    }
}

#[test]
fn a_held_stop_keeps_serve_and_start_from_running() {
    let mut daemon = Daemon::start(DaemonOptions::default());
    assert_exit(&daemon.cli(&["stop", "--hold"]), 0);
    assert!(daemon.wait_exited().success());
    assert!(daemon.data("server/stop-request").exists());
    let held = json_line(&daemon.cli(&["status"]));
    assert_eq!(
        (&held["running"], &held["stopRequested"]),
        (&serde_json::json!(false), &serde_json::json!(true)),
        "{held}"
    );

    let serve = daemon.cli(&["serve"]);
    assert_exit(&serve, 0);
    assert_eq!(stderr(&serve).lines().count(), 1, "{}", stderr(&serve));

    let start = daemon.cli(&["start"]);
    assert_exit(&start, 1);
    let typed: serde_json::Value = serde_json::from_str(stderr(&start).trim()).unwrap();
    assert_eq!(typed["reason"], "stopped", "{typed}");
    assert!(daemon.endpoint_record().is_none());

    let started = daemon.cli(&["start", "--clear-stop"]);
    assert_exit(&started, 0);
    assert_eq!(json_line(&started)["running"], true);
    assert!(!daemon.data("server/stop-request").exists());
    let cleared = json_line(&daemon.cli(&["status"]));
    assert!(cleared.get("stopRequested").is_none(), "{cleared}");
    assert_exit(&daemon.cli(&["stop"]), 0);
    assert!(!daemon.data("server/stop-request").exists());
}

#[test]
fn the_private_agent_helper_directory_is_refused_before_any_boot_effects() {
    let daemon = Daemon::new(DaemonOptions::default());
    let home = daemon.sandbox().home();
    let private = home.join(".minicode/prod/agent-cli");
    std::fs::create_dir_all(&private).unwrap();
    let helper = private.join("minicode-cli");
    symlink("private-helper", &helper).unwrap();
    let data = daemon.data_dir();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(&private, data.join("agent-cli")).unwrap();
    for args in [["stop", "--hold"], ["start", "--clear-stop"]] {
        let result = daemon.cli(&args);
        assert_exit(&result, 2);
        assert!(stderr(&result).contains("overlaps the private Minicode state"));
    }
    assert_eq!(
        std::fs::read_link(&helper).unwrap(),
        Path::new("private-helper")
    );
    assert_eq!(std::fs::read_dir(&private).unwrap().count(), 1);
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
    assert!(!home.join(".minicode-public/worktrees").exists());
}

#[test]
fn an_explicit_state_path_does_not_bypass_classification_without_home() {
    let daemon = Daemon::new(DaemonOptions::default());
    let private = daemon.sandbox().home().join(".minicode");
    let state = private.join("prod/would-be-public");
    let result = daemon
        .command()
        .env_remove("HOME")
        .args(["stop", "--hold", "--data-dir"])
        .arg(&state)
        .output()
        .unwrap();
    assert_exit(&result, 2);
    assert!(stderr(&result).contains("HOME"));
    assert!(!private.exists());
}
