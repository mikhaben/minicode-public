use std::path::Path;
use std::process::{Child, Stdio};
use std::time::Duration;

use minicode_client::{CallError, Step};
use minicode_protocol::backend::{
    BackendReleaseUpdate, BackendReserveUpdate, BackendStatusTopic, NoParams, ReserveUpdateParams,
};
use minicode_protocol::text_runs::{TextRun, TextRunRef, TextRunStatus, TextRunTopic};
use serde_json::{Value, json};

use super::super::{assert_exit, json_line, read_json};
use super::{assert_untouched, message, wire_error};
use crate::flow::command;
use crate::support::catalogs::StartupCatalogs;
use crate::support::daemon::{DaemonOptions, TestClient, wait_exit, wait_for_file_within};
use crate::support::fake::Fake;
use crate::support::service::{Build, ServiceFixture};

const OTHER_GENERATION: &str = "MINICODE_TEST_OTHER_GENERATION_BUILD";

const WITHOUT_RESERVED_STOP: &str = "MINICODE_TEST_WITHOUT_RESERVED_STOP_BUILD";

const BEFORE_OTHER_GENERATION_STOP: &str = "service.install.before_other_generation_stop";

const RESERVED_BEFORE_STOP: &str = "lifecycle.stop.reserved_before_stop";

const STOP_REQUESTER_LEFT: &str = "serve.stop_requester_left";

const TEXT_RUN_HELD: &str = "text_run.held";

const ISOLATED_TEXT_MODEL: &str = "claude:haiku-5-5";

const INSTALL_WAIT: Duration = Duration::from_secs(80);

fn release(pause: &Path, point: &str) {
    std::fs::write(pause.join(format!("{point}.release")), b"").unwrap();
}

fn reached(pause: &Path, point: &str) {
    wait_for_file_within(&pause.join(format!("{point}.reached")), INSTALL_WAIT);
}

fn install_refusal(install: &mut Child) -> Value {
    let status = wait_exit(install, INSTALL_WAIT).expect("the install finished");
    let mut refusal = String::new();
    std::io::Read::read_to_string(&mut install.stderr.take().unwrap(), &mut refusal).unwrap();
    assert!(!status.success(), "{refusal}");
    serde_json::from_str(refusal.trim()).unwrap()
}

fn text_fake(fixture: &ServiceFixture, scenario: &str) -> Fake {
    Fake::new_in("claude", &[], fixture.daemon().sandbox().root()).with_text_runs(&[scenario])
}

fn install_with_fake(fixture: &ServiceFixture, build: &Build, fake: &Fake, pause: Option<&str>) {
    let mut env = Fake::options_all(&[fake]).env;
    if let Some(points) = pause {
        env.push(("MINICODE_TEST_PAUSE".into(), points.into()));
    }
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_exit(&fixture.install(build, &env), 0);
}

async fn start_text_run(
    client: &TestClient,
    fixture: &ServiceFixture,
    run_id: &str,
    model: &str,
) -> Result<(), CallError> {
    let cwd = fixture.daemon().sandbox().root().join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    command::<TextRun>(
        client,
        run_id,
        json!({ "harness": "claude", "model": model, "cwd": cwd,
            "prompt": "contract text run", "purpose": "branch" }),
    )
    .await
    .map(drop)
}

#[track_caller]
fn refused_as_reserved(started: Result<(), CallError>) {
    match started {
        Err(CallError::Server(error)) => {
            assert_eq!(
                error.reason.as_deref(),
                Some("update_reserved"),
                "{error:?}"
            );
        }
        other => panic!("expected busy update_reserved, got {other:?}"),
    }
}

async fn text_run_done(client: &TestClient, run_id: &str) {
    let mut view = client
        .subscribe::<TextRunTopic>(TextRunRef {
            run_id: run_id.to_owned(),
        })
        .await
        .unwrap();
    tokio::time::timeout(INSTALL_WAIT, async {
        loop {
            let value = match view.next().await {
                Step::Snapshot { data, .. } | Step::Event { data, .. } => data,
                other => panic!("the text run's topic ended: {other:?}"),
            };
            assert_ne!(value.status, TextRunStatus::Error, "{value:?}");
            if value.status == TextRunStatus::Done {
                return;
            }
        }
    })
    .await
    .expect("the text run finished");
}

async fn backend_until(client: &TestClient, done: impl Fn(u32, bool) -> bool) {
    let mut status = client
        .subscribe::<BackendStatusTopic>(NoParams {})
        .await
        .unwrap();
    tokio::time::timeout(INSTALL_WAIT, async {
        loop {
            let data = match status.next().await {
                Step::Snapshot { data, .. } | Step::Event { data, .. } => data,
                other => panic!("expected backend status, got {other:?}"),
            };
            if done(data.running.total, data.update_reserved) {
                return;
            }
        }
    })
    .await
    .expect("the backend status reached the awaited state");
}

fn last_install(fixture: &ServiceFixture) -> Value {
    read_json(&fixture.daemon().data("server/last-install.json"))
}

fn catalog_env(catalogs: &StartupCatalogs) -> Vec<(String, String)> {
    catalogs.options(DaemonOptions::default()).env
}

fn install_held_by_catalogs(fixture: &ServiceFixture, build: &Build) -> StartupCatalogs {
    let catalogs = StartupCatalogs::new_in(fixture.daemon().sandbox().root());
    let env = catalog_env(&catalogs);
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_exit(&fixture.install(build, &env), 0);
    catalogs
}

#[tokio::test]
async fn an_install_during_boot_waits_for_the_booting_daemon() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);
    fixture.stop();
    let mut booting = fixture
        .launcher(
            &["serve"],
            &[("MINICODE_TEST_PAUSE", "serve.before_store_open")],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pause = fixture.daemon().sandbox().root().join("pause");
    wait_for_file_within(&pause.join("serve.before_store_open.reached"), INSTALL_WAIT);
    let before = fixture.calls().len();

    let mut install = fixture
        .install_command(&b, &[], &[])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        install.try_wait().unwrap().is_none(),
        "the install ended while the daemon was still booting"
    );
    assert_untouched(&fixture.calls()[before..]);
    assert!(booting.try_wait().unwrap().is_none());

    std::fs::write(pause.join("serve.before_store_open.release"), b"").unwrap();
    let status = wait_exit(&mut install, INSTALL_WAIT).expect("the install finished");
    let mut refusal = String::new();
    std::io::Read::read_to_string(&mut install.stderr.take().unwrap(), &mut refusal).unwrap();
    assert!(status.success(), "{status}: {refusal}");
    assert!(wait_exit(&mut booting, INSTALL_WAIT).is_some());
    assert_eq!(fixture.answering().await, b.id);
    assert_eq!(last_install(&fixture)["outcome"], "installed");
}

#[tokio::test]
async fn a_refusal_that_changed_nothing_is_not_recorded() {
    let fixture = ServiceFixture::new();
    let (a, b, c) = (
        fixture.payload("a"),
        fixture.payload("b"),
        fixture.payload("c"),
    );
    assert_exit(&fixture.install(&b, &[]), 0);
    let recorded = std::fs::read(fixture.daemon().data("server/last-install.json")).unwrap();
    assert_eq!(last_install(&fixture)["buildId"], b.id.as_str());

    let older = fixture.install(&a, &[]);
    assert_exit(&older, 78);
    assert_eq!(wire_error(&older)["reason"], "older_build");
    assert_exit(&fixture.service(&["stop"]), 0);
    let before = fixture.calls().len();
    let stopped = fixture.install(&c, &[]);
    assert_exit(&stopped, 1);
    assert_eq!(wire_error(&stopped)["reason"], "stopped");
    assert_untouched(&fixture.calls()[before..]);
    assert_eq!(
        std::fs::read(fixture.daemon().data("server/last-install.json")).unwrap(),
        recorded
    );

    assert_exit(&fixture.install_with(&c, &["--clear-stop"], &[]), 0);
    assert_eq!(fixture.answering().await, c.id);
    assert!(!fixture.daemon().data("server/stop-request").exists());
}

#[tokio::test]
async fn a_build_that_does_not_boot_is_recorded_rolled_back() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);

    let output = fixture.install(&b, &[("MINICODE_TEST_FAIL_SERVE_BUILD", &b.id)]);
    assert_exit(&output, 1);
    let status = json_line(&fixture.status());
    let last = &status["lastInstall"];
    assert_eq!(last["buildId"], b.id.as_str(), "{status}");
    assert_eq!(last["outcome"], "rolled_back", "{status}");
    assert_eq!(last["reason"], "service_not_started", "{status}");
    assert!(
        last["message"]
            .as_str()
            .is_some_and(|text| text.contains("fault test_failure")),
        "{status}"
    );
    assert_eq!(fixture.answering().await, a.id);
}

#[tokio::test]
async fn an_idle_daemon_of_another_generation_is_replaced() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);
    let before = fixture.calls().len();

    let refused = fixture.install(&b, &[(OTHER_GENERATION, &a.id)]);
    assert_exit(&refused, 1);
    assert_eq!(wire_error(&refused)["reason"], "protocol_mismatch");
    assert_untouched(&fixture.calls()[before..]);
    assert_eq!(fixture.answering().await, a.id);

    let replaced = fixture.install_with(
        &b,
        &["--replace-other-generation"],
        &[(OTHER_GENERATION, &a.id)],
    );
    assert_exit(&replaced, 0);
    assert_eq!(fixture.answering().await, b.id);
    assert_eq!(last_install(&fixture)["outcome"], "installed");
}

#[tokio::test]
async fn a_busy_daemon_of_another_generation_is_kept_without_the_interrupt_flag() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    let catalogs = install_held_by_catalogs(&fixture, &a);
    catalogs.started().await;
    let recorded = std::fs::read(fixture.daemon().data("server/last-install.json")).unwrap();
    let before = fixture.calls().len();

    let busy = fixture.install_with(
        &b,
        &["--replace-other-generation"],
        &[(OTHER_GENERATION, &a.id)],
    );
    assert_exit(&busy, 1);
    assert_eq!(
        wire_error(&busy)["reason"],
        "running_work",
        "{}",
        message(&busy)
    );
    assert_untouched(&fixture.calls()[before..]);
    assert_eq!(fixture.answering().await, a.id);
    assert_eq!(
        std::fs::read(fixture.daemon().data("server/last-install.json")).unwrap(),
        recorded
    );

    let interrupted = fixture.install_with(
        &b,
        &["--replace-other-generation", "--interrupt-work"],
        &[(OTHER_GENERATION, &a.id)],
    );
    assert_exit(&interrupted, 0);
    assert_eq!(fixture.answering().await, b.id);
}

#[tokio::test]
async fn an_update_reserved_while_a_cross_generation_install_waits_to_stop_keeps_the_old_daemon() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);
    let incumbent = fixture.daemon().endpoint().pid;
    let recorded = std::fs::read(fixture.daemon().data("server/last-install.json")).unwrap();
    let before = fixture.calls().len();
    let mut install = fixture
        .install_command(
            &b,
            &["--replace-other-generation"],
            &[
                (OTHER_GENERATION, &a.id),
                ("MINICODE_TEST_PAUSE", BEFORE_OTHER_GENERATION_STOP),
            ],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pause = fixture.daemon().sandbox().root().join("pause");
    wait_for_file_within(
        &pause.join(format!("{BEFORE_OTHER_GENERATION_STOP}.reached")),
        INSTALL_WAIT,
    );
    let holder = fixture.daemon().connect().await;
    let reserved = holder
        .call::<BackendReserveUpdate>(ReserveUpdateParams {
            build_id: "c".repeat(64),
        })
        .await
        .unwrap();
    assert!(reserved.reserved);

    release(&pause, BEFORE_OTHER_GENERATION_STOP);
    let refusal = install_refusal(&mut install);
    assert_eq!(refusal["reason"], "already_reserved", "{refusal}");
    assert_untouched(&fixture.calls()[before..]);
    assert_eq!(fixture.daemon().endpoint().pid, incumbent);
    assert_eq!(fixture.answering().await, a.id);
    assert_eq!(
        std::fs::read(fixture.daemon().data("server/last-install.json")).unwrap(),
        recorded
    );
    holder
        .call::<BackendReleaseUpdate>(NoParams {})
        .await
        .unwrap();
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_busy_bundled_daemon_of_another_generation_is_not_replaced_without_a_stop_launcher() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    let catalogs = install_held_by_catalogs(&fixture, &a);
    catalogs.started().await;
    let daemon = fixture.daemon();
    let unit = std::fs::read(fixture.unit_file()).unwrap();
    let endpoint = daemon.endpoint();
    let install = last_install(&fixture);
    let calls = fixture.calls().len();
    let runtimes = fixture.runtime_builds();
    std::fs::remove_file(daemon.data("bin/minicode-public-host")).unwrap();
    let result = fixture.install_with(
        &b,
        &["--replace-other-generation"],
        &[(OTHER_GENERATION, &a.id)],
    );
    assert_exit(&result, 1);
    assert_untouched(&fixture.calls()[calls..]);
    assert_eq!(fixture.runtime_builds(), runtimes);
    assert_eq!(std::fs::read(fixture.unit_file()).unwrap(), unit);
    assert_eq!(daemon.endpoint().pid, endpoint.pid);
    assert_eq!(last_install(&fixture), install);
    assert_eq!(wire_error(&result)["reason"], "public_stop_unavailable");
    let client = daemon.connect().await;
    catalogs.settle(daemon, &client).await;
    assert!(
        client
            .call::<BackendReserveUpdate>(ReserveUpdateParams { build_id: b.id })
            .await
            .unwrap()
            .reserved
    );
    client
        .call::<BackendReleaseUpdate>(NoParams {})
        .await
        .unwrap();
}

#[tokio::test]
async fn a_rejected_final_stop_target_never_unloads_the_old_daemon() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);
    let daemon = fixture.daemon();
    let unit = std::fs::read(fixture.unit_file()).unwrap();
    let endpoint = daemon.endpoint();
    let install = last_install(&fixture);
    let calls = fixture.calls().len();
    let mut child = fixture
        .install_command(
            &b,
            &["--replace-other-generation"],
            &[
                (OTHER_GENERATION, &a.id),
                ("MINICODE_TEST_PAUSE", BEFORE_OTHER_GENERATION_STOP),
            ],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pause = daemon.sandbox().root().join("pause");
    reached(&pause, BEFORE_OTHER_GENERATION_STOP);
    let wrapper = daemon.data("bin/minicode-public-host");
    let text = std::fs::read_to_string(&wrapper).unwrap();
    let member = text
        .split("exec \"$BASE/current/")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let selected = daemon.data("current").join(member);
    std::fs::remove_file(&selected).unwrap();
    std::fs::write(&selected, b"not the public executable").unwrap();
    release(&pause, BEFORE_OTHER_GENERATION_STOP);
    let refusal = install_refusal(&mut child);
    assert_untouched(&fixture.calls()[calls..]);
    assert_eq!(daemon.endpoint().pid, endpoint.pid);
    assert_eq!(std::fs::read(fixture.unit_file()).unwrap(), unit);
    assert_eq!(last_install(&fixture), install);
    assert_eq!(refusal["reason"], "public_stop_unavailable", "{refusal}");
    assert_eq!(fixture.answering().await, a.id);
}

#[tokio::test]
async fn a_text_run_admitted_while_a_cross_generation_install_waits_to_stop_keeps_the_old_daemon() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    let claude = text_fake(&fixture, "claude/47-held-text.jsonl");
    install_with_fake(&fixture, &a, &claude, Some(TEXT_RUN_HELD));
    let incumbent = fixture.daemon().endpoint().pid;
    let before = fixture.calls().len();
    let mut install = fixture
        .install_command(
            &b,
            &["--replace-other-generation"],
            &[
                (OTHER_GENERATION, &a.id),
                ("MINICODE_TEST_PAUSE", BEFORE_OTHER_GENERATION_STOP),
            ],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pause = fixture.daemon().sandbox().root().join("pause");
    reached(&pause, BEFORE_OTHER_GENERATION_STOP);
    let client = fixture.daemon().connect().await;
    start_text_run(
        &client,
        &fixture,
        "admitted-while-staging",
        "claude:haiku-4-5",
    )
    .await
    .unwrap();
    reached(&pause, TEXT_RUN_HELD);

    release(&pause, BEFORE_OTHER_GENERATION_STOP);
    let refusal = install_refusal(&mut install);
    assert_eq!(refusal["reason"], "running_work", "{refusal}");
    assert_untouched(&fixture.calls()[before..]);
    assert_eq!(fixture.daemon().endpoint().pid, incumbent);
    assert_eq!(fixture.answering().await, a.id);

    release(&pause, TEXT_RUN_HELD);
    text_run_done(&client, "admitted-while-staging").await;
    assert_eq!(claude.text_starts().len(), 1);
}

#[tokio::test]
async fn the_reserving_stop_keeps_new_work_out_until_the_daemon_has_stopped() {
    let fixture = ServiceFixture::new();
    let a = fixture.payload("a");
    let claude = text_fake(&fixture, "claude/27-isolated-text.jsonl");
    install_with_fake(&fixture, &a, &claude, Some(STOP_REQUESTER_LEFT));
    let observer = fixture.daemon().connect().await;
    backend_until(&observer, |running, _| running == 0).await;
    drop(observer);
    let build = "b".repeat(64);
    let mut stop = fixture
        .launcher(
            &["stop", "--reserve-update", &build],
            &[("MINICODE_TEST_PAUSE", RESERVED_BEFORE_STOP)],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pause = fixture.daemon().sandbox().root().join("pause");
    reached(&pause, RESERVED_BEFORE_STOP);
    let reserved = fixture.daemon().connect().await;
    backend_until(&reserved, |_, update_reserved| update_reserved).await;
    refused_as_reserved(
        start_text_run(&reserved, &fixture, "before-the-stop", ISOLATED_TEXT_MODEL).await,
    );
    drop(reserved);

    release(&pause, RESERVED_BEFORE_STOP);
    reached(&pause, STOP_REQUESTER_LEFT);
    let stopping = fixture.daemon().connect().await;
    backend_until(&stopping, |_, update_reserved| update_reserved).await;
    refused_as_reserved(
        start_text_run(
            &stopping,
            &fixture,
            "after-the-stop-request",
            ISOLATED_TEXT_MODEL,
        )
        .await,
    );
    drop(stopping);

    release(&pause, STOP_REQUESTER_LEFT);
    let status = wait_exit(&mut stop, INSTALL_WAIT).expect("the stop finished");
    assert!(status.success(), "{status}");
    let state = fixture.launcher(&["status"], &[]).output().unwrap();
    assert_eq!(json_line(&state)["running"], false);
    assert!(
        claude.text_starts().is_empty(),
        "no work started between the reservation and the daemon's exit"
    );
}

#[tokio::test]
async fn a_reserving_stop_that_dies_before_it_stops_releases_the_reservation() {
    let fixture = ServiceFixture::new();
    let a = fixture.payload("a");
    let claude = text_fake(&fixture, "claude/27-isolated-text.jsonl");
    install_with_fake(&fixture, &a, &claude, None);
    let incumbent = fixture.daemon().endpoint().pid;
    let client = fixture.daemon().connect().await;
    backend_until(&client, |running, _| running == 0).await;
    let build = "b".repeat(64);
    let mut stop = fixture
        .launcher(
            &["stop", "--reserve-update", &build],
            &[("MINICODE_TEST_PAUSE", RESERVED_BEFORE_STOP)],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pause = fixture.daemon().sandbox().root().join("pause");
    reached(&pause, RESERVED_BEFORE_STOP);
    backend_until(&client, |_, update_reserved| update_reserved).await;

    stop.kill().unwrap();
    stop.wait().unwrap();
    backend_until(&client, |_, update_reserved| !update_reserved).await;
    assert_eq!(fixture.daemon().endpoint().pid, incumbent);
    start_text_run(
        &client,
        &fixture,
        "after-the-lost-stop",
        ISOLATED_TEXT_MODEL,
    )
    .await
    .unwrap();
    text_run_done(&client, "after-the-lost-stop").await;
}

#[tokio::test]
async fn the_reserving_stop_keeps_a_daemon_that_runs_work_and_stops_it_once_idle() {
    let fixture = ServiceFixture::new();
    let a = fixture.payload("a");
    let catalogs = install_held_by_catalogs(&fixture, &a);
    catalogs.started().await;
    let incumbent = fixture.daemon().endpoint().pid;
    let build = "b".repeat(64);

    let busy = fixture
        .launcher(&["stop", "--reserve-update", &build], &[])
        .output()
        .unwrap();
    assert_exit(&busy, 1);
    assert_eq!(
        wire_error(&busy)["reason"],
        "running_work",
        "{}",
        message(&busy)
    );
    assert_eq!(fixture.daemon().endpoint().pid, incumbent);
    assert_eq!(fixture.answering().await, a.id);

    let client = fixture.daemon().connect().await;
    catalogs.settle(fixture.daemon(), &client).await;
    drop(client);
    let idle = fixture
        .launcher(&["stop", "--reserve-update", &build], &[])
        .output()
        .unwrap();
    assert_exit(&idle, 0);
    let state = fixture.launcher(&["status"], &[]).output().unwrap();
    assert_eq!(json_line(&state)["running"], false);
}

#[tokio::test]
async fn another_generation_whose_launcher_cannot_reserve_is_replaced_only_with_the_interrupt_flag()
{
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);
    let before = fixture.calls().len();
    let env = [
        (OTHER_GENERATION, a.id.as_str()),
        (WITHOUT_RESERVED_STOP, a.id.as_str()),
    ];

    let refused = fixture.install_with(&b, &["--replace-other-generation"], &env);
    assert_exit(&refused, 1);
    assert_eq!(
        wire_error(&refused)["reason"],
        "reserved_stop_unavailable",
        "{}",
        message(&refused)
    );
    assert_untouched(&fixture.calls()[before..]);
    assert_eq!(fixture.answering().await, a.id);

    let confirmed = fixture.install_with(
        &b,
        &["--replace-other-generation", "--interrupt-work"],
        &env,
    );
    assert_exit(&confirmed, 0);
    assert_eq!(fixture.answering().await, b.id);
}

#[tokio::test]
async fn a_busy_daemon_of_this_generation_is_replaced_with_the_interrupt_flag() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    let catalogs = install_held_by_catalogs(&fixture, &a);
    catalogs.started().await;

    let busy = fixture.install(&b, &[]);
    assert_exit(&busy, 1);
    assert_eq!(wire_error(&busy)["reason"], "running_work");
    assert_eq!(fixture.answering().await, a.id);

    assert_exit(&fixture.install_with(&b, &["--interrupt-work"], &[]), 0);
    assert_eq!(fixture.answering().await, b.id);
}

#[tokio::test]
async fn a_rollback_to_another_generation_is_recorded_rolled_back() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);

    let output = fixture.install_with(
        &b,
        &["--replace-other-generation"],
        &[
            (OTHER_GENERATION, &a.id),
            ("MINICODE_TEST_FAIL_SERVE_BUILD", &b.id),
        ],
    );
    assert_exit(&output, 1);
    assert!(
        message(&output).contains(&format!("the previous build {} is serving again", a.id)),
        "{}",
        message(&output)
    );
    let last = last_install(&fixture);
    assert_eq!(last["buildId"], b.id.as_str(), "{last}");
    assert_eq!(last["outcome"], "rolled_back", "{last}");
    assert_eq!(fixture.answering().await, a.id);
}

const SERVED_WITHIN: Duration = Duration::from_secs(30);

fn install_killed_before_the_new_build_answers(
    fixture: &ServiceFixture,
    build: &Build,
    env: &[(&str, &str)],
) {
    let point = "serve.lock_taken";
    let mut env = env.to_vec();
    env.push(("MINICODE_TEST_PAUSE", point));
    let mut install = fixture
        .install_command(build, &[], &env)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pause = fixture.daemon().sandbox().root().join("pause");
    wait_for_file_within(&pause.join(format!("{point}.reached")), INSTALL_WAIT);
    install.kill().unwrap();
    install.wait().unwrap();
    std::fs::write(pause.join(format!("{point}.release")), b"").unwrap();
}

fn last_good_build(fixture: &ServiceFixture) -> Value {
    json_line(&fixture.status())["lastGoodBuildId"].clone()
}

#[tokio::test]
async fn a_build_serving_after_its_installer_was_killed_becomes_the_last_good_one() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);

    install_killed_before_the_new_build_answers(&fixture, &b, &[]);
    let deadline = std::time::Instant::now() + SERVED_WITHIN;
    while last_good_build(&fixture) != b.id.as_str() {
        assert!(
            std::time::Instant::now() < deadline,
            "build {} serves, but the rollback target is still {}",
            b.id,
            last_good_build(&fixture)
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(fixture.answering().await, b.id);
}

#[tokio::test]
async fn a_build_that_never_serves_after_its_installer_was_killed_is_never_the_last_good_one() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);

    install_killed_before_the_new_build_answers(
        &fixture,
        &b,
        &[("MINICODE_TEST_FAIL_SERVE_BUILD", &b.id)],
    );
    wait_for_file_within(&fixture.daemon().data("server/fault.json"), SERVED_WITHIN);
    let status = json_line(&fixture.status());
    assert_eq!(status["fault"]["build"], b.id.as_str(), "{status}");
    assert_eq!(
        status["lastGoodBuildId"],
        a.id.as_str(),
        "a build that failed to serve names the rollback target: {status}"
    );
}

#[tokio::test]
async fn a_build_serving_from_outside_the_installed_runtime_never_becomes_the_last_good_one() {
    let fixture = ServiceFixture::new();
    let (a, b) = (fixture.payload("a"), fixture.payload("b"));
    assert_exit(&fixture.install(&a, &[]), 0);
    let a_runtime = fixture.runtime_good().unwrap();
    assert_exit(&fixture.install(&b, &[]), 0);
    fixture.stop();
    std::fs::write(
        fixture.daemon().data("runtime-good"),
        a_runtime.to_str().unwrap(),
    )
    .unwrap();

    let mut outside = fixture
        .payload_command(&b, &["serve"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + SERVED_WITHIN;
    while fixture
        .daemon()
        .endpoint_record()
        .is_none_or(|record| record.build != b.id)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "build {} never served",
            b.id
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(fixture.answering().await, b.id);
    assert_eq!(
        last_good_build(&fixture),
        a.id.as_str(),
        "the installed build run from its payload folder, outside current/, is not the rollback target"
    );
    outside.kill().unwrap();
    outside.wait().unwrap();
}
