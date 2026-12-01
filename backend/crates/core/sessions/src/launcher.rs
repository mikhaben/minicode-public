use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::FutureExt;
use futures::future::BoxFuture;
use tokio_util::sync::CancellationToken;

use super::catalog::{CatalogSource, Discovered, agent_models};
use super::catalog_work::CatalogWork;
use super::core::SessionLauncher;
use super::core::configure::AppliedConfig;
use super::decide::continue_command_id;
use super::text_runs::TextRunPlace;
use minicode_harness::api::{CatalogContext, Harness, OpenRequest, ResumeRef, TurnConfig};
use minicode_harness::binaries::{HarnessBinaries, child_environment, native_place_variables};
use minicode_harness::data_folders::DataFolders;
use minicode_kernel::error::{BackendError, ErrorCode};
use minicode_kernel::{EnvMap, GuardConfig, SessionId};
use minicode_platform::fs::ensure_private_dir;
use minicode_platform::process::LoginEnvironment;
use minicode_protocol::HarnessId;
use minicode_protocol::sessions::{Block, Session};
use minicode_protocol::settings::{SettingChange, SettingKey};
use minicode_runtime::WorkFence;
use minicode_runtime::settings::SettingsService;

pub struct ProcessLauncher {
    harnesses: BTreeMap<HarnessId, Arc<dyn Harness>>,
    settings: SettingsService,
    login: Arc<LoginEnvironment>,
    guard: GuardConfig,
    data_dir: PathBuf,
    folders: Option<DataFolders>,
    catalog_work: CatalogWork,
}

impl ProcessLauncher {
    pub fn new(
        harnesses: Vec<Arc<dyn Harness>>,
        settings: SettingsService,
        login: Arc<LoginEnvironment>,
        guard: GuardConfig,
        data_dir: PathBuf,
    ) -> ProcessLauncher {
        ProcessLauncher {
            harnesses: harnesses
                .into_iter()
                .map(|harness| (harness.descriptor().id, harness))
                .collect(),
            settings,
            login,
            guard,
            data_dir,
            folders: None,
            catalog_work: CatalogWork::default(),
        }
    }

    pub fn with_data_folders(mut self, folders: DataFolders) -> ProcessLauncher {
        self.folders = Some(folders);
        self
    }

    pub fn with_catalog_fence(mut self, fence: WorkFence) -> Self {
        self.catalog_work = CatalogWork::new(fence);
        self
    }

    fn child_env(&self, harness: HarnessId, inherited: &EnvMap, binary: &Path) -> EnvMap {
        child_env(
            self.folders.as_ref(),
            harness,
            inherited,
            &self.native_place(),
            binary,
        )
    }

    pub fn binaries(&self) -> HarnessBinaries {
        let binaries = HarnessBinaries::new(
            self.settings.clone(),
            Arc::clone(&self.login),
            self.guard.clone(),
            self.harnesses.values().map(|harness| harness.descriptor()),
        );
        match &self.folders {
            Some(folders) => binaries.with_data_folders(folders.clone()),
            None => binaries,
        }
    }

    fn native_place(&self) -> Vec<&'static str> {
        native_place_variables(self.harnesses.values().map(|harness| harness.descriptor()))
    }

    fn state_dir(&self, id: HarnessId) -> Result<PathBuf, BackendError> {
        let dir = self.data_dir.join("harnesses").join(id.as_str());
        ensure_private_dir(&dir).map_err(|error| {
            BackendError::new(
                ErrorCode::Internal,
                format!("cannot create {}: {error}", dir.display()),
            )
        })?;
        Ok(dir)
    }

    async fn user_hooks(&self, id: HarnessId) -> Result<bool, BackendError> {
        let governed = self
            .harnesses
            .get(&id)
            .is_some_and(|harness| harness.descriptor().capabilities.user_hooks);
        if !governed {
            return Ok(false);
        }
        let values = self
            .settings
            .values(vec![SettingKey::ProvidersClaudeHooks])
            .await?;
        Ok(values
            .into_iter()
            .any(|change| matches!(change, SettingChange::ProvidersClaudeHooks(true))))
    }

    async fn subagents_off(&self, id: HarnessId) -> Result<bool, BackendError> {
        let governed = self
            .harnesses
            .get(&id)
            .is_some_and(|harness| harness.descriptor().capabilities.builtin_subagents);
        if !governed {
            return Ok(false);
        }
        let values = self
            .settings
            .values(vec![SettingKey::AgentsDisableBuiltinSubagents])
            .await?;
        Ok(values
            .into_iter()
            .any(|change| matches!(change, SettingChange::AgentsDisableBuiltinSubagents(true))))
    }
}

impl SessionLauncher for ProcessLauncher {
    fn idle_compaction_stamp(&self, session: &Session) -> Option<String> {
        use sha2::{Digest, Sha256};
        let folder = self.folders.as_ref()?.effective(session.harness)?;
        Some(hex::encode(Sha256::digest(format!("{folder:?}"))))
    }

    fn remove_objectives_file(&self, session_id: &str) -> Result<(), BackendError> {
        for id in self.harnesses.keys() {
            let path = self
                .data_dir
                .join("harnesses")
                .join(id.as_str())
                .join("objectives")
                .join(format!("{session_id}.md"));
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(BackendError::new(
                        ErrorCode::Internal,
                        format!("cannot remove {}: {error}", path.display()),
                    ));
                }
            }
        }
        Ok(())
    }

    fn harness(&self, id: HarnessId) -> Option<Arc<dyn Harness>> {
        self.harnesses.get(&id).cloned()
    }

    fn registered(&self) -> Vec<Arc<dyn Harness>> {
        self.harnesses.values().cloned().collect()
    }

    fn open_request(
        &self,
        session: &Session,
        resume: Option<ResumeRef>,
    ) -> BoxFuture<'_, Result<OpenRequest, BackendError>> {
        let id = session.harness;
        let cwd = PathBuf::from(&session.cwd);
        let session_id = SessionId(session.id.clone());
        let resume_required = resume.is_some() && continues(session);
        async move {
            let binary = self.binaries().resolve(id).await?;
            let env = self.child_env(id, &self.login.get().await, &binary);
            Ok(OpenRequest {
                cwd,
                binary,
                env,
                config: TurnConfig::default(),
                instructions: None,
                objectives_delivered: None,
                grant: None,
                resume,
                resume_empty: false,
                new_session_id: None,
                resume_required,
                restore: None,
                media: None,
                edits: None,
                user_hooks: self.user_hooks(id).await?,
                disable_builtin_subagents: self.subagents_off(id).await?,
                session_id,
                terminate: CancellationToken::new(),
                guard: self.guard.clone(),
                state_dir: self.state_dir(id)?,
                reconnect_delay: None,
            })
        }
        .boxed()
    }

    fn applied_config(
        &self,
        session: &Session,
    ) -> BoxFuture<'_, Result<AppliedConfig, BackendError>> {
        let cwd = PathBuf::from(&session.cwd);
        let id = session.harness;
        async move {
            Ok(AppliedConfig {
                grant: false,
                user_hooks: self.user_hooks(id).await?,
                disable_builtin_subagents: self.subagents_off(id).await?,
                cwd,
            })
        }
        .boxed()
    }

    fn catalog(&self) -> Option<&dyn CatalogSource> {
        Some(self)
    }

    fn text_run_place(&self, id: HarnessId) -> BoxFuture<'_, Result<TextRunPlace, BackendError>> {
        async move {
            let binary = self.binaries().resolve(id).await?;
            Ok(TextRunPlace {
                env: self.child_env(id, &self.login.get().await, &binary),
                binary,
                guard: self.guard.clone(),
                state_dir: self.state_dir(id)?,
            })
        }
        .boxed()
    }
}

impl CatalogSource for ProcessLauncher {
    fn home(&self) -> Result<PathBuf, BackendError> {
        self.login
            .inherited()
            .0
            .get(std::ffi::OsStr::new("HOME"))
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                BackendError::new(ErrorCode::Unavailable, "this machine names no home folder")
            })
    }
    fn scope<'a>(
        &'a self,
        id: HarnessId,
        binary: &'a Path,
        cwd: &'a Path,
        models: &'a mut Vec<minicode_protocol::sessions::AgentModel>,
    ) -> BoxFuture<'a, ()> {
        async move {
            if let Some(harness) = self.harnesses.get(&id) {
                let env = self.child_env(id, self.login.inherited(), binary);
                harness.scope_models(&env, cwd, models);
            }
        }
        .boxed()
    }
    fn close(&self) -> BoxFuture<'_, ()> {
        self.catalog_work.close().boxed()
    }
    fn harnesses(&self) -> Vec<HarnessId> {
        self.harnesses.keys().copied().collect()
    }

    fn binary(&self, id: HarnessId) -> BoxFuture<'_, Result<PathBuf, BackendError>> {
        let settings = self.settings.clone();
        let login = Arc::clone(&self.login);
        let descriptors: Vec<_> = self
            .harnesses
            .values()
            .map(|harness| harness.descriptor().clone())
            .collect();
        let folders = self.folders.clone();
        self.catalog_work.run(id, self.guard.clone(), move |guard| {
            async move {
                let binaries = HarnessBinaries::new(settings, login, guard, descriptors.iter());
                let binaries = match folders {
                    Some(folders) => binaries.with_data_folders(folders),
                    None => binaries,
                };
                binaries.resolve(id).await
            }
            .boxed()
        })
    }

    fn discover(
        &self,
        id: HarnessId,
        binary: PathBuf,
        cwd: PathBuf,
    ) -> BoxFuture<'static, Result<Discovered, BackendError>> {
        let harness = self.harnesses.get(&id).cloned();
        let native_place = self.native_place();
        let folders = self.folders.clone();
        let login = Arc::clone(&self.login);
        let state_dir = self.state_dir(id);
        self.catalog_work.run(id, self.guard.clone(), move |guard| {
            async move {
                let harness = harness.ok_or_else(|| {
                    BackendError::new(
                        ErrorCode::Unavailable,
                        format!("{} doesn't run here", id.as_str()),
                    )
                })?;
                let native_prefix = harness.descriptor().models.native_prefix;
                let state_dir = state_dir?;
                let mut env = child_env(
                    folders.as_ref(),
                    id,
                    &login.get().await,
                    &native_place,
                    &binary,
                );
                env.0
                    .insert(minicode_harness::api::MODEL_CATALOG_ENV.into(), "1".into());
                let listed = harness
                    .catalog(CatalogContext {
                        env,
                        binary,
                        cwd,
                        guard,
                        state_dir,
                    })
                    .await;
                let models = listed.map_err(|error| match error {
                    minicode_harness::api::HarnessError::Refused(refused) => refused,
                    other => BackendError::new(ErrorCode::Unavailable, other.to_string()),
                })?;
                Ok(agent_models(id, native_prefix, models))
            }
            .boxed()
        })
    }
}

fn continues(session: &Session) -> bool {
    let blocks = &session.blocks;
    let Some(at) = blocks
        .iter()
        .rposition(|block| matches!(**block, Block::User(_)))
    else {
        return false;
    };
    at > 0 && blocks[at].id() == continue_command_id(&session.id, blocks[at - 1].id())
}

fn child_env(
    folders: Option<&DataFolders>,
    harness: HarnessId,
    inherited: &EnvMap,
    native_place: &[&str],
    binary: &Path,
) -> EnvMap {
    let mut env = child_environment(inherited, native_place, binary);
    if let Some(folders) = folders {
        folders.apply(harness, &mut env);
    }
    env
}

#[cfg(test)]
mod tests {
    use minicode_integrations::claude;
    use std::collections::BTreeMap;

    use super::*;
    use minicode_protocol::sessions::{RuntimeMode, SystemBlock, UserBlock};
    use minicode_transcript::continuation::CONTINUE_PROMPT;

    fn user(id: &str, text: &str) -> Block {
        Block::User(UserBlock {
            id: id.to_owned(),
            text: text.to_owned(),
            attachments: Vec::new(),
            started_at: None,
            duration_ms: None,
            turn_model: None,
            provider_turn_id: None,
            turn_metrics: None,
            ..UserBlock::default()
        })
    }

    fn notice(id: &str) -> Block {
        Block::System(SystemBlock {
            id: id.to_owned(),
            text: "The backend stopped during this turn.".to_owned(),
            notice: None,
            interjection: None,
            auth_required: false,
            start_timed_out: false,
        })
    }

    fn session(blocks: Vec<Block>) -> Session {
        Session {
            id: "s1".to_owned(),
            harness: claude::ID,
            model: "claude:sonnet-5".to_owned(),
            model_settings: BTreeMap::new(),
            runtime_mode: RuntimeMode::Supervised,
            title: "Title".to_owned(),
            cwd: "/project".to_owned(),
            busy: true,
            background_tasks: Vec::new(),
            background_agents: 0,
            native_agents: Vec::new(),
            provider_retry: None,
            queued_messages: Vec::new(),
            sending: Vec::new(),
            queue_status: None,
            queue_pause: None,
            uncertain_queue_ids: Vec::new(),
            editing_queued_message_id: None,
            usage_limit: None,
            provider_session_id: Some("conversation".to_owned()),
            provider_transcript: None,
            handoff: None,
            context: None,
            linked_work_item: None,
            pending_question: None,
            branch: None,
            worktree_cwd: None,
            workspace_mode: None,
            worktree_base: None,
            worktree_removed: false,
            automation_id: None,
            inbox_ask: None,
            blocks: blocks.into_iter().map(Arc::new).collect(),
            parent_session_id: None,
            fallback_disabled: false,
            fallback_models: Vec::new(),
        }
    }

    #[test]
    fn only_boot_recoverys_continue_requires_its_conversation() {
        let continued = continue_command_id("s1", "n1");
        assert!(continues(&session(vec![
            user("u1", "Count"),
            notice("n1"),
            user(&continued, CONTINUE_PROMPT),
        ])));
        assert!(!continues(&session(vec![
            user("u1", "Count"),
            notice("n1"),
            user("typed", CONTINUE_PROMPT),
        ])));
        assert!(!continues(&session(vec![
            user("u1", "Count"),
            notice("n1"),
            user(&continued, CONTINUE_PROMPT),
            user("u2", "Go on"),
        ])));
        assert!(!continues(&session(vec![user(
            &continued,
            CONTINUE_PROMPT
        )])));
    }
}
