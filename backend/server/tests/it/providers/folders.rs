use std::path::Path;

use minicode_client::{CallError, Step};
use minicode_kernel::error::ErrorCode;
use minicode_protocol::HarnessId;
use minicode_protocol::context::{SkillsTopic, SkillsTopicParams};
use minicode_protocol::providers::{
    ProviderDataFolder, ProvidersSetDataFolder, ProvidersSetDataFolderParams,
};
use minicode_protocol::sessions::{ModelsList, ModelsListParams};
use minicode_testkit::scenario::FakeLogRecord;

use crate::support::daemon::{Daemon, DaemonOptions, TestClient};
use crate::support::fake::Fake;

async fn set_folder(
    client: &TestClient,
    harness: &str,
    path: Option<&Path>,
) -> Result<ProviderDataFolder, CallError> {
    client
        .call::<ProvidersSetDataFolder>(ProvidersSetDataFolderParams {
            harness: HarnessId::new(harness),
            path: path.map(|path| path.display().to_string()),
        })
        .await
}

fn data_folder(daemon: &Daemon, name: &str, marker: &str) -> std::path::PathBuf {
    let folder = daemon.sandbox().home().join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(marker), "{}").unwrap();
    folder
}

fn refused<T: std::fmt::Debug>(
    result: Result<T, CallError>,
) -> minicode_kernel::error::BackendError {
    match result {
        Err(CallError::Server(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn codex_daemon(scenarios: &[&str], pause: Option<&str>) -> (Daemon, Fake) {
    let fake = Fake::new("codex", &[]).with_catalog(scenarios[0]);
    let mut options = fake.options();
    options.env.extend([
        (
            "MINICODE_FAKE_LOG_ENV".to_owned(),
            "MINICODE_HOST,CODEX_HOME".to_owned(),
        ),
        ("CODEX_HOME".to_owned(), "~/inherited".to_owned()),
    ]);
    if let Some(pause) = pause {
        options
            .env
            .push(("MINICODE_TEST_PAUSE".to_owned(), pause.to_owned()));
    }
    (Daemon::start(options), fake)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_explicit_default_codex_home_overrides_the_inherited_one() {
    let (daemon, fake) = codex_daemon(&["codex/23-catalog.jsonl"], None);
    let client = daemon.connect().await;
    let codex = daemon.sandbox().home().join(".codex");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(codex.join("config.toml"), "").unwrap();
    let set = set_folder(&client, "codex", Some(Path::new("~/.codex")))
        .await
        .unwrap();
    assert_eq!(
        set,
        ProviderDataFolder {
            path: codex.display().to_string(),
            native: false,
        }
    );
    client
        .call::<ModelsList>(ModelsListParams {
            project_id: None,
            harnesses: Some(vec![HarnessId::new("codex")]),
        })
        .await
        .unwrap();
    fake.wait("catalog uses configured home", |log| log.iter().any(|record| matches!(record,
        FakeLogRecord::Started { env, catalog: true, .. } if env.get("CODEX_HOME") == Some(&codex.display().to_string())
    ))).await;
    let starts = fake.catalog_starts();
    let start = starts.last().unwrap();
    assert_eq!(
        start.env.get("CODEX_HOME").map(String::as_str),
        Some(codex.display().to_string().as_str())
    );
}

fn skill(root: &Path, name: &str) {
    let dir = root.join("skills").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: test\n---\n"),
    )
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn pi_and_codex_skills_follow_the_folder() {
    let daemon = Daemon::start(DaemonOptions::default());
    let client = daemon.connect().await;
    let pi = data_folder(&daemon, "pi-data", "settings.json");
    let codex = data_folder(&daemon, "codex-data", "config.toml");
    skill(&pi, "pi-moved");
    skill(&codex, "codex-moved");
    skill(&daemon.sandbox().home().join(".pi/agent"), "pi-default");
    set_folder(&client, "pi", Some(&pi)).await.unwrap();
    set_folder(&client, "codex", Some(&codex)).await.unwrap();
    let mut skills = client
        .subscribe::<SkillsTopic>(SkillsTopicParams::default())
        .await
        .unwrap();
    let listed = match skills.next().await {
        Step::Snapshot { data, .. } => data,
        other => panic!("the skills topic opened with {other:?}"),
    };
    let names: Vec<(&str, Vec<&str>)> = listed
        .skills
        .iter()
        .map(|skill| {
            let harnesses = skill.harnesses.iter().map(|id| id.as_str()).collect();
            (skill.name.as_str(), harnesses)
        })
        .collect();
    assert!(names.contains(&("pi-moved", vec!["pi"])), "{names:?}");
    assert!(names.contains(&("codex-moved", vec!["codex"])), "{names:?}");
    assert!(
        !names.iter().any(|(name, _)| *name == "pi-default"),
        "{names:?}"
    );
}

async fn inspected_folder(client: &TestClient, harness: &str) -> Option<String> {
    use minicode_protocol::providers::{ProvidersInspect, ProvidersInspectParams};
    client
        .call::<ProvidersInspect>(ProvidersInspectParams {
            provider: HarnessId::new(harness),
            binary_path: None,
        })
        .await
        .unwrap()
        .data_folder
}

#[tokio::test(flavor = "multi_thread")]
async fn an_inherited_codex_home_is_the_folder_of_the_readers_and_the_child() {
    let fake = Fake::new("codex", &[]).with_catalog("codex/23-catalog.jsonl");
    let mut options = fake.options();
    options.env.extend([
        (
            "MINICODE_FAKE_LOG_ENV".to_owned(),
            "MINICODE_HOST,CODEX_HOME".to_owned(),
        ),
        (
            "MINICODE_FAKE_VERSION_CODEX".to_owned(),
            "codex-cli 0.125.0".to_owned(),
        ),
        ("CODEX_HOME".to_owned(), "~/elsewhere".to_owned()),
    ]);
    let daemon = Daemon::start(options);
    let client = daemon.connect().await;
    let folder = daemon.sandbox().home().join("elsewhere");
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(
        inspected_folder(&client, "codex").await,
        Some(folder.display().to_string())
    );
    client
        .call::<ModelsList>(ModelsListParams {
            project_id: None,
            harnesses: Some(vec![HarnessId::new("codex")]),
        })
        .await
        .unwrap();
    let starts = fake.catalog_starts();
    let [start] = &starts[..] else {
        panic!("{starts:#?}");
    };
    assert_eq!(
        start.env.get("CODEX_HOME").map(String::as_str),
        Some("~/elsewhere")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_inherited_claude_config_dir_moves_neither_the_readers_nor_the_child() {
    let tools = tempfile::Builder::new()
        .prefix("mctools")
        .tempdir_in("/tmp")
        .unwrap();
    let fake = Fake::new_in("claude", &[], tools.path()).with_catalog("claude/22-catalog.jsonl");
    let mut options = fake.options();
    options.env.extend([
        (
            "MINICODE_FAKE_LOG_ENV".to_owned(),
            "MINICODE_HOST,CLAUDE_CONFIG_DIR".to_owned(),
        ),
        (
            "CLAUDE_CONFIG_DIR".to_owned(),
            tools.path().join("elsewhere").display().to_string(),
        ),
    ]);
    let daemon = Daemon::start(options);
    let client = daemon.connect().await;
    let native = daemon
        .sandbox()
        .home()
        .join(".claude")
        .display()
        .to_string();
    assert_eq!(
        inspected_folder(&client, "claude").await,
        Some(native.clone())
    );
    client
        .call::<ModelsList>(ModelsListParams {
            project_id: None,
            harnesses: Some(vec![HarnessId::new("claude")]),
        })
        .await
        .unwrap();
    let starts = fake.catalog_starts();
    assert!(!starts.is_empty());
    assert!(
        starts
            .iter()
            .all(|start| !start.env.contains_key("CLAUDE_CONFIG_DIR"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_claude_turn_uses_the_selected_cli_folder_without_injecting_credentials() {
    use crate::flow::{Flow, create, send};
    use minicode_testkit::scenario::LOGGED_ENV_ENV;

    let flow = Flow::with_fake(
        Fake::new("claude", &["flow/approval.jsonl"]),
        &[(
            LOGGED_ENV_ENV,
            "CLAUDE_CONFIG_DIR,CLAUDE_SECURESTORAGE_CONFIG_DIR,CLAUDE_CODE_OAUTH_TOKEN",
        )],
    );
    let client = flow.daemon.connect().await;
    let folder = data_folder(&flow.daemon, "claude-selected", "settings.json");
    let folder = folder.display().to_string();
    let selected = set_folder(&client, "claude", Some(Path::new(&folder)))
        .await
        .unwrap();
    assert_eq!(selected.path, folder);
    let project = flow.open_project(&client).await;
    let session = create(&client, "create", &project).await;
    send(&client, "send", &session, "List the files")
        .await
        .unwrap();
    let log = flow
        .fake
        .wait("the turn launches", |records| {
            !crate::support::fake::starts(records).is_empty()
        })
        .await;

    let starts = crate::support::fake::starts(&log);
    let env = &starts[0].env;
    assert_eq!(env.get("CLAUDE_CONFIG_DIR"), Some(&folder));
    assert_eq!(env.get("CLAUDE_SECURESTORAGE_CONFIG_DIR"), Some(&folder));
    assert!(!env.contains_key("CLAUDE_CODE_OAUTH_TOKEN"));
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_folder_requests_keep_both_settings_without_touching_cli_files() {
    use minicode_protocol::settings::{SettingChange, SettingKey, SettingsGet, SettingsGetParams};

    let daemon = Daemon::start(DaemonOptions::default());
    let client = daemon.connect().await;
    let other = daemon.connect().await;
    let claude = data_folder(&daemon, "claude-work", "settings.json");
    let codex = data_folder(&daemon, "codex-work", "config.toml");
    let marker = codex.join("auth.json");
    std::fs::write(&marker, "fixture bytes, not a login").unwrap();
    let (first, second) = tokio::join!(
        set_folder(&client, "claude", Some(&claude)),
        set_folder(&other, "codex", Some(&codex))
    );
    assert_eq!(first.unwrap().path, claude.display().to_string());
    assert_eq!(second.unwrap().path, codex.display().to_string());
    let saved = client
        .call::<SettingsGet>(SettingsGetParams {
            keys: vec![SettingKey::ProvidersDataFolders],
        })
        .await
        .unwrap();
    let expected = [
        (HarnessId::new("claude"), claude.display().to_string()),
        (HarnessId::new("codex"), codex.display().to_string()),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        saved.values,
        [SettingChange::ProvidersDataFolders(expected)]
    );
    assert_eq!(
        inspected_folder(&client, "claude").await.as_deref(),
        claude.to_str()
    );
    assert_eq!(
        inspected_folder(&client, "codex").await.as_deref(),
        codex.to_str()
    );
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "fixture bytes, not a login"
    );
    assert!(!claude.join("auth.json").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_selection_validates_paths_and_refuses_plain_setting_writes() {
    let daemon = Daemon::start(DaemonOptions::default());
    let client = daemon.connect().await;
    let empty = daemon.sandbox().root().join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert_eq!(
        refused(set_folder(&client, "claude", Some(&empty)).await)
            .reason
            .as_deref(),
        Some("no_markers")
    );
    assert_eq!(
        refused(set_folder(&client, "opencode", Some(&empty)).await)
            .reason
            .as_deref(),
        Some("folder_fixed")
    );
    let direct = client.request(minicode_client::RawRequest {
        method: "settings.set".into(),
        params: serde_json::json!({ "key": "providers.dataFolders", "value": { "codex": "~/x" } }),
        command_id: None,
        env: None,
    }).await;
    let refused = refused(direct);
    assert_eq!(
        (refused.code, refused.reason.as_deref()),
        (ErrorCode::BadRequest, Some("use_set_data_folder"))
    );
}
