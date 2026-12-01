use std::path::PathBuf;
use std::sync::Arc;

use minicode_harness::api::Harness;
use minicode_harness::data_folders::DataFolders;
use minicode_integrations::{claude, codex, opencode, pi};

use minicode_kernel::GuardConfig;
use minicode_platform::process::LoginEnvironment;
use minicode_protocol::HarnessId;
use minicode_protocol::settings::SettingChange;
use minicode_sessions::core::SessionLauncher;
use minicode_sessions::launcher::ProcessLauncher;

use super::Fixture;

#[tokio::test]
async fn a_cli_folder_change_invalidates_idle_compaction_provenance() {
    let fixture = Fixture::new().await;
    let settings = fixture.settings();
    let claude: Arc<dyn Harness> = Arc::from(claude::harness());
    let env = fixture.sandbox.env();
    let launcher = ProcessLauncher::new(
        vec![Arc::clone(&claude)],
        settings.clone(),
        Arc::new(LoginEnvironment::inherited_only(env.clone())),
        GuardConfig {
            guard_exe: PathBuf::from(crate::support::HOST),
            admission: None,
        },
        fixture.sandbox.root().join("data"),
    )
    .with_data_folders(DataFolders::new(
        [claude.descriptor()],
        fixture.sandbox.home().to_owned(),
        env,
        Some(settings.subscribe().await.unwrap().1),
    ));
    let session = fixture.session("s1", Vec::new()).session;
    let native = launcher.idle_compaction_stamp(&session).unwrap();
    settings
        .set_provider_folder(
            claude.descriptor().id,
            Some(
                fixture
                    .sandbox
                    .home()
                    .join("selected")
                    .display()
                    .to_string(),
            ),
        )
        .await
        .unwrap();
    let selected = launcher.idle_compaction_stamp(&session).unwrap();
    assert_ne!(native, selected);
    assert_eq!(launcher.idle_compaction_stamp(&session), Some(selected));
}

#[tokio::test]
async fn only_claude_follows_the_hooks_setting() {
    let fixture = Fixture::new().await;
    let settings = fixture.settings();
    let harnesses: Vec<Arc<dyn Harness>> = vec![
        Arc::from(claude::harness()),
        Arc::from(codex::harness()),
        Arc::from(opencode::harness()),
        Arc::from(pi::harness()),
    ];
    let launcher = ProcessLauncher::new(
        harnesses,
        settings.clone(),
        Arc::new(LoginEnvironment::new(None, true)),
        GuardConfig {
            guard_exe: PathBuf::from(crate::support::HOST),
            admission: None,
        },
        fixture.sandbox.root().join("data"),
    );
    let hooks = |harness: HarnessId| {
        let mut value = fixture.session("s1", Vec::new());
        value.session.harness = harness;
        let launcher = &launcher;
        async move {
            launcher
                .applied_config(&value.session)
                .await
                .unwrap()
                .user_hooks
        }
    };
    let others = [
        HarnessId::new("codex"),
        HarnessId::new("opencode"),
        HarnessId::new("pi"),
    ];
    for on in [true, false] {
        settings
            .set(SettingChange::ProvidersClaudeHooks(on))
            .await
            .unwrap();
        assert_eq!(hooks(HarnessId::new("claude")).await, on);
        for harness in others {
            assert!(!hooks(harness).await, "{harness:?} with the setting {on}");
        }
    }
}

#[tokio::test]
async fn every_harness_but_pi_follows_the_subagent_setting() {
    let fixture = Fixture::new().await;
    let settings = fixture.settings();
    let harnesses: Vec<Arc<dyn Harness>> = vec![
        Arc::from(claude::harness()),
        Arc::from(codex::harness()),
        Arc::from(opencode::harness()),
        Arc::from(pi::harness()),
    ];
    let launcher = ProcessLauncher::new(
        harnesses,
        settings.clone(),
        Arc::new(LoginEnvironment::new(None, true)),
        GuardConfig {
            guard_exe: PathBuf::from(crate::support::HOST),
            admission: None,
        },
        fixture.sandbox.root().join("data"),
    );
    let off = |harness: HarnessId| {
        let mut value = fixture.session("s1", Vec::new());
        value.session.harness = harness;
        let launcher = &launcher;
        async move {
            launcher
                .applied_config(&value.session)
                .await
                .unwrap()
                .disable_builtin_subagents
        }
    };
    let governed = [
        HarnessId::new("claude"),
        HarnessId::new("codex"),
        HarnessId::new("opencode"),
    ];
    for on in [true, false] {
        settings
            .set(SettingChange::AgentsDisableBuiltinSubagents(on))
            .await
            .unwrap();
        for harness in governed {
            assert_eq!(off(harness).await, on, "{harness:?} with the setting {on}");
        }
        assert!(!off(HarnessId::new("pi")).await, "pi with the setting {on}");
    }
}
