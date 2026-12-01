use std::path::{Path, PathBuf};

use minicode_kernel::LimitExceeded;
use minicode_kernel::error::{BackendError, ErrorCode};
use minicode_protocol::HarnessId;
use minicode_protocol::providers::{
    FolderInspection, FolderProblem, ProviderDataFolder, ProvidersInspectFolder,
    ProvidersSetDataFolder,
};
use minicode_runtime::Registrar;
use minicode_runtime::settings::SettingsService;

use super::{AccountFolder, DataFolders, normalize};
use crate::harness_updates::HarnessUpdatesModule;

const DATA_FOLDER_CHARS: u64 = 4096;

fn changeable(folders: &DataFolders, harness: HarnessId) -> Result<AccountFolder, BackendError> {
    if let Some(folder) = folders.account_folder(harness) {
        return Ok(folder);
    }
    Err(if folders.knows(harness) {
        BackendError::new(
            ErrorCode::BadRequest,
            format!(
                "{}'s data folder follows its own rule and can't be changed",
                harness.as_str()
            ),
        )
        .with_reason("folder_fixed")
    } else {
        BackendError::new(
            ErrorCode::BadRequest,
            format!("{} keeps no data folder here", harness.as_str()),
        )
        .with_reason("unknown_harness")
    })
}

fn folder_path(raw: &str, home: &Path) -> Result<PathBuf, BackendError> {
    let chars = raw.chars().count() as u64;
    if chars > DATA_FOLDER_CHARS {
        return Err(BackendError::limit(
            LimitExceeded {
                name: "data_folder_chars",
                limit: DATA_FOLDER_CHARS,
                actual: chars,
            },
            "The folder path is too long:",
        ));
    }
    normalize(raw, home).ok_or_else(|| {
        BackendError::new(
            ErrorCode::BadRequest,
            "A data folder is an absolute path or one starting with ~/",
        )
        .with_reason("invalid_path")
    })
}

async fn inspect(folder: &AccountFolder, path: &Path) -> FolderInspection {
    let shown = path.display().to_string();
    let problem = |error| FolderInspection {
        path: shown.clone(),
        found: Vec::new(),
        error: Some(error),
    };
    match tokio::fs::metadata(path).await {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return problem(FolderProblem::NotADirectory),
        Err(_) => return problem(FolderProblem::NotFound),
    }
    let mut found = Vec::new();
    for marker in folder.markers {
        if tokio::fs::symlink_metadata(path.join(marker)).await.is_ok() {
            found.push((*marker).to_owned());
        }
    }
    FolderInspection {
        path: shown,
        error: found.is_empty().then_some(FolderProblem::NoMarkers),
        found,
    }
}

fn problem_reason(problem: FolderProblem) -> &'static str {
    match problem {
        FolderProblem::NotFound => "not_found",
        FolderProblem::NotADirectory => "not_a_directory",
        FolderProblem::NoMarkers => "no_markers",
        FolderProblem::Unknown => "unknown",
    }
}

impl DataFolders {
    async fn set_folder(
        &self,
        settings: &SettingsService,
        harness: HarnessId,
        path: Option<&str>,
    ) -> Result<ProviderDataFolder, BackendError> {
        let rule = changeable(self, harness)?;
        let path = match path {
            Some(path) => {
                let path = folder_path(path, self.home())?;
                let inspected = inspect(&rule, &path).await;
                if let Some(problem) = inspected.error {
                    return Err(BackendError::new(
                        ErrorCode::BadRequest,
                        format!(
                            "{} isn't {}'s data folder ({})",
                            path.display(),
                            harness.as_str(),
                            problem_reason(problem)
                        ),
                    )
                    .with_reason(problem_reason(problem)));
                }
                Some(inspected.path)
            }
            None => None,
        };
        let effective = self
            .effective_with(harness, path.as_deref())
            .ok_or_else(|| BackendError::new(ErrorCode::Internal, "the data folder has no rule"))?;
        settings.set_provider_folder(harness, path).await?;
        Ok(ProviderDataFolder {
            path: effective.path.display().to_string(),
            native: effective.native,
        })
    }

    async fn inspect_folder(
        &self,
        harness: HarnessId,
        path: &str,
    ) -> Result<FolderInspection, BackendError> {
        let rule = changeable(self, harness)?;
        let path = folder_path(path, self.home())?;
        Ok(inspect(&rule, &path).await)
    }
}

pub(crate) fn register(api: &mut Registrar<HarnessUpdatesModule>) {
    api.capability("data-folders-v1");
    api.method::<ProvidersSetDataFolder, _, _>(|m, _ctx, params| async move {
        m.folders
            .set_folder(&m.settings, params.harness, params.path.as_deref())
            .await
    });
    api.method::<ProvidersInspectFolder, _, _>(|m, _ctx, params| async move {
        m.folders.inspect_folder(params.harness, &params.path).await
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const PI: AccountFolder = AccountFolder {
        env: "PI_CODING_AGENT_DIR",
        default_rel: ".pi/agent",
        first_of_list: false,
        place_env: &[],
        markers: &["auth.json", "settings.json"],
    };

    #[tokio::test]
    async fn data_folders_inspection_names_why_a_folder_isnt_the_clis() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        assert_eq!(
            inspect(&PI, &missing).await.error,
            Some(FolderProblem::NotFound)
        );
        let file = root.path().join("file");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(
            inspect(&PI, &file).await.error,
            Some(FolderProblem::NotADirectory)
        );
        assert_eq!(
            inspect(&PI, root.path()).await.error,
            Some(FolderProblem::NoMarkers)
        );
        std::fs::write(root.path().join("settings.json"), "{}").unwrap();
        let found = inspect(&PI, root.path()).await;
        assert_eq!(
            (found.error, found.found),
            (None, vec!["settings.json".to_owned()])
        );
    }

    #[test]
    fn data_folders_paths_are_bounded_and_absolute() {
        let home = Path::new("/home/u");
        let long = format!("/{}", "a".repeat(4096));
        let error = folder_path(&long, home).unwrap_err();
        assert!(
            error
                .message
                .ends_with("data_folder_chars=4096, asked for 4097"),
            "{}",
            error.message
        );
        assert_eq!(
            folder_path("work", home).unwrap_err().reason.as_deref(),
            Some("invalid_path")
        );
        assert_eq!(
            folder_path("~/pi", home).unwrap(),
            PathBuf::from("/home/u/pi")
        );
    }
}
