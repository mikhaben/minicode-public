use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::FutureExt;
use futures::future::BoxFuture;

use minicode_context::cli::{CliPlace, CliPlaces};
use minicode_context::history::{ClaudeHistory, ClaudePlaceRoot};
use minicode_context::notes::NotesService;
use minicode_context::{
    ContextModule, ContextParts, ContextService, HarnessCommands, ProjectFiles, ProjectFolders,
    SessionContextSource,
};
use minicode_harness::api::{Capabilities, CatalogContext, Harness, HarnessError, NativeCommand};
use minicode_harness::data_folders::DataFolders;
use minicode_kernel::error::{BackendError, ErrorCode};
use minicode_kernel::{Clock, EnvMap, SessionId};
use minicode_platform::store::Store;
use minicode_protocol::{AppId, HarnessId};
use minicode_runtime::blobs::BlobStore;
use minicode_runtime::settings::SettingsService;
use minicode_sessions::api::{SessionLauncher, read};
use minicode_sessions::ports::{PromptContext, PromptPreparer};

pub(crate) struct ContextDeps {
    pub settings: SettingsService,
    pub files: Arc<dyn ProjectFiles>,
    pub store: Store,
    pub harnesses: Vec<Arc<dyn Harness>>,
    pub launcher: Arc<dyn SessionLauncher>,
    pub clock: Clock,
    pub home: PathBuf,
    pub variables: EnvMap,
    pub folders: DataFolders,
    pub user_umask: u32,
    pub blobs: Arc<dyn BlobStore>,
}

pub(crate) fn context(
    deps: ContextDeps,
) -> (Arc<ContextModule>, Arc<dyn PromptPreparer>, NotesService) {
    let sessions = Arc::new(SessionContexts {
        store: deps.store.clone(),
    });
    let claude = deps
        .harnesses
        .iter()
        .find(|harness| harness.history().is_some())
        .cloned();
    let history = claude.map(|claude| {
        let places = Arc::new(ClaudePlaces {
            folders: deps.folders.clone(),
            harness: claude.descriptor().id,
        });
        ClaudeHistory::new(claude, places)
    });
    let cli = Arc::new(ConfiguredCli {
        launcher: Arc::clone(&deps.launcher),
        user_umask: deps.user_umask,
    });
    let integrations: Arc<[Arc<dyn Harness>]> = deps.harnesses.clone().into();
    let harnesses = Arc::new(LaunchedHarnesses {
        harnesses: deps
            .harnesses
            .into_iter()
            .map(|harness| (harness.descriptor().id, harness))
            .collect(),
        launcher: deps.launcher,
    });
    let notes = NotesService::new(deps.store, deps.clock, Some(deps.home.clone()), deps.blobs);
    let service = ContextService::new(ContextParts {
        settings: deps.settings,
        files: deps.files,
        sessions: Arc::clone(&sessions) as Arc<dyn SessionContextSource>,
        projects: sessions,
        harnesses,
        notes: notes.clone(),
        home: Some(deps.home),
        cli,
        variables: deps.variables,
        integrations,
        history,
        folders: Some(deps.folders),
    });
    (
        ContextModule::new(service.clone()),
        Arc::new(service),
        notes,
    )
}

struct SessionContexts {
    store: Store,
}

impl SessionContextSource for SessionContexts {
    fn context<'a>(
        &'a self,
        owner: AppId,
        id: &'a SessionId,
    ) -> BoxFuture<'a, Result<PromptContext, BackendError>> {
        async move {
            let summary = read::summary(&self.store, owner, id)
                .await?
                .ok_or_else(|| {
                    BackendError::new(
                        ErrorCode::NotFound,
                        format!("Session {} was not found", id.0),
                    )
                    .with_reason("session_not_found")
                })?;
            Ok(PromptContext {
                harness: summary.harness,
                cwd: PathBuf::from(summary.cwd),
                session_id: Some(id.clone()),
                project_id: Some(summary.project_id),
            })
        }
        .boxed()
    }
}

impl ProjectFolders for SessionContexts {
    fn project_cwd<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<PathBuf, BackendError>> {
        async move { Ok(PathBuf::from(read::project(&self.store, id).await?.cwd)) }.boxed()
    }
}

struct LaunchedHarnesses {
    harnesses: BTreeMap<HarnessId, Arc<dyn Harness>>,
    launcher: Arc<dyn SessionLauncher>,
}

impl HarnessCommands for LaunchedHarnesses {
    fn capabilities(&self, id: HarnessId) -> Option<Capabilities> {
        let harness = self.harnesses.get(&id)?;
        Some(harness.descriptor().capabilities.clone())
    }

    fn discover<'a>(
        &'a self,
        id: HarnessId,
        cwd: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<NativeCommand>, BackendError>> {
        async move {
            let Some(commands) = self
                .harnesses
                .get(&id)
                .and_then(|harness| harness.commands())
            else {
                return Ok(Vec::new());
            };
            let place = self.launcher.text_run_place(id).await?;
            let ctx = CatalogContext {
                binary: place.binary,
                env: place.env,
                cwd: cwd.to_owned(),
                guard: place.guard,
                state_dir: place.state_dir,
            };
            commands.discover(ctx).await.map_err(|error| match error {
                HarnessError::Refused(refused) => refused,
                error => BackendError::new(
                    ErrorCode::Unavailable,
                    format!("{} can't list its commands: {error}", id.as_str()),
                ),
            })
        }
        .boxed()
    }
}

struct ConfiguredCli {
    launcher: Arc<dyn SessionLauncher>,
    user_umask: u32,
}

impl CliPlaces for ConfiguredCli {
    fn place(&self, harness: HarnessId) -> BoxFuture<'_, Result<CliPlace, BackendError>> {
        async move {
            let place = self.launcher.text_run_place(harness).await?;
            Ok(CliPlace {
                binary: place.binary,
                env: place.env,
                guard: place.guard,
                user_umask: self.user_umask,
            })
        }
        .boxed()
    }
}

struct ClaudePlaces {
    folders: DataFolders,
    harness: HarnessId,
}

impl ClaudePlaceRoot for ClaudePlaces {
    fn root(&self) -> BoxFuture<'_, Result<PathBuf, BackendError>> {
        futures::future::ready(
            self.folders
                .effective(self.harness)
                .map(|folder| folder.path)
                .ok_or_else(|| {
                    BackendError::new(ErrorCode::Unavailable, "Claude has no data folder")
                }),
        )
        .boxed()
    }
}
