use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui::{App, AppContext, Context, Task};
use minicode_connection::link::HeldSessions;
use minicode_connection::minicode_client::Step;
use minicode_connection::minicode_peer_store::dev_namespace;
use minicode_connection::minicode_protocol::history::{FoldersState, SessionFolder};
use minicode_connection::minicode_protocol::organization::PinsView;
use minicode_connection::minicode_protocol::sessions::{
    HostProject, HostSessionSummary, SessionsListSnapshot,
};
use minicode_connection::peers::Peer;

use crate::device::WriteFailure;
use serde::{Deserialize, Serialize};

use super::Workspace;
use crate::scope::unscoped;
use crate::sessions::Feed;

pub(super) const SAVED_LISTS_VERSION: u32 = 1;
const DISK_WRITE_DELAY: std::time::Duration = std::time::Duration::from_millis(2_000);
pub(super) const LOCAL_KEY: &str = ".local";
const LOCAL_FILE: &str = ".local.json";

#[derive(Default)]
pub(super) struct RemoteLists {
    pub(super) held: HashMap<String, HeldSessions>,
    pub(super) peers_listed: bool,
    pub(super) machines_listed: bool,
    pub(super) local_seeds: Option<super::local_lists::LocalSeeds>,
    pub(super) live: HashSet<String>,
    pub(super) listing: HashSet<String>,
    projects: HashMap<String, Vec<HostProject>>,
    local_projects: Vec<HostProject>,
    read: HashSet<String>,
    due: HashMap<String, Task<()>>,
    writing: HashMap<String, bool>,
    swept: bool,
}

impl RemoteLists {
    pub(super) fn projects_listed(&mut self, env: Option<&str>, projects: &[HostProject]) {
        match env {
            Some(env) => {
                self.projects.insert(env.to_owned(), projects.to_vec());
            }
            None => self.local_projects = projects.to_vec(),
        }
    }

    pub(super) fn applied(&mut self, item: &Feed) {
        match item {
            Feed::Projects { env: Some(env), .. } => {
                self.live.insert(env.clone());
            }
            Feed::Sessions { project_id, step } => {
                if !matches!(step, Ok(Step::Event { .. })) {
                    self.listing.remove(project_id);
                }
                if matches!(step, Ok(Step::Snapshot { .. } | Step::Event { .. }))
                    && let Some(held) = self.held.get(project_id)
                {
                    held.applied();
                }
            }
            Feed::Closed {
                source: crate::sessions::Source::Sessions,
                project_id,
            } => {
                self.listing.remove(project_id);
            }
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedLists {
    pub(super) version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) environment_id: Option<String>,
    pub(super) projects: Vec<HostProject>,
    pub(super) lists: Vec<SavedList>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedList {
    pub(super) project_id: String,
    pub(super) build: Option<String>,
    pub(super) rows: Vec<HostSessionSummary>,
    pub(super) folders: Vec<SessionFolder>,
    pub(super) pins: Vec<String>,
}

pub(super) fn changed_machine(item: &Feed) -> Option<String> {
    let env = match item {
        Feed::Projects { env, .. } => env.clone(),
        Feed::Sessions { project_id, .. }
        | Feed::Folders { project_id, .. }
        | Feed::Pins { project_id, .. } => unscoped(project_id).0,
        _ => return None,
    };
    Some(env.unwrap_or_else(|| LOCAL_KEY.to_owned()))
}

fn saved_lists_directory(cache: &Path, dev: bool) -> PathBuf {
    cache.join(if dev {
        "remote-lists-dev"
    } else {
        "remote-lists"
    })
}

pub(super) fn directory_in(cache: &Path) -> Option<PathBuf> {
    let chosen = std::env::var("MINICODE_NAMESPACE").ok();
    let dev = dev_namespace(cfg!(debug_assertions), chosen.as_deref()).ok()?;
    Some(saved_lists_directory(cache, dev))
}

fn directory(cx: &App) -> Option<PathBuf> {
    cx.try_global::<crate::settings::runtime::SettingsRuntime>()
        .and_then(|runtime| directory_in(&runtime.cache))
}

pub(super) fn local_file(directory: &Path) -> PathBuf {
    directory.join(LOCAL_FILE)
}

fn file(directory: &Path, env: &str) -> Result<PathBuf, String> {
    let plain = !env.is_empty()
        && !env.starts_with('.')
        && env
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if plain {
        Ok(directory.join(format!("{env}.json")))
    } else {
        Err(format!(
            "Machine {env:?} has an environment id that cannot name a file, so its lists are not saved on this computer"
        ))
    }
}

fn remote_lists_key(env: &str) -> String {
    format!("save-remote-lists-{env}")
}

fn write(directory: &Path, path: &Path, saved: &SavedLists) -> Result<(), WriteFailure> {
    std::fs::create_dir_all(directory)?;
    let text = serde_json::to_vec(saved).map_err(|error| WriteFailure::other(error.to_string()))?;
    let temporary = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
    let written = std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, path));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

fn read_text(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Reading {} failed: {error}", path.display())),
    }
}

fn parse(text: &[u8]) -> Result<SavedLists, String> {
    match serde_json::from_slice::<SavedLists>(text) {
        Ok(saved) if saved.version == SAVED_LISTS_VERSION => Ok(saved),
        Ok(saved) => Err(format!(
            "it is version {}, not {SAVED_LISTS_VERSION}",
            saved.version
        )),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn read_kept(path: &Path) -> Result<Option<SavedLists>, String> {
    let Some(text) = read_text(path)? else {
        return Ok(None);
    };
    parse(&text).map(Some).map_err(|problem| {
        format!(
            "The saved lists in {} could not be read and are not shown ({problem})",
            path.display()
        )
    })
}

fn read(path: &Path) -> Result<Option<SavedLists>, String> {
    let Some(text) = read_text(path)? else {
        return Ok(None);
    };
    let problem = match parse(&text) {
        Ok(saved) => return Ok(Some(saved)),
        Err(problem) => problem,
    };
    let removed = std::fs::remove_file(path).map_or_else(
        |error| format!("; removing it failed: {error}"),
        |_| String::new(),
    );
    Err(format!(
        "The saved lists in {} could not be read and were dropped ({problem}){removed}",
        path.display()
    ))
}

fn sweep(directory: &Path, kept: &HashSet<String>) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .filter(|name| *name != LOCAL_FILE)
                .and_then(|name| name.split(".json").next())
                .is_some_and(|env| !kept.contains(env))
        })
        .filter_map(|path| remove(&path).err())
        .collect()
}

fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!(
            "Deleting a removed machine's lists at {} failed: {error}",
            path.display()
        )),
        _ => Ok(()),
    }
}

impl Workspace {
    pub(super) fn machine_unreachable(&self, env: Option<&str>) -> bool {
        env.is_some_and(|env| !self.remotes.contains_key(env))
    }

    pub(super) fn item_unreachable(&self, item: &crate::rail::Item) -> bool {
        use crate::rail::{Item, SectionKind};
        let env = match item {
            Item::Session(card) => unscoped(&card.id).0,
            Item::Header {
                kind: SectionKind::Project { project, .. } | SectionKind::Folder { project, .. },
                ..
            }
            | Item::NewSession { project, .. } => self
                .sessions
                .projects()
                .iter()
                .find(|owner| minicode_app_client::rules::paths::path_key(&owner.cwd) == *project)
                .and_then(|owner| owner.env.clone()),
            Item::Header { .. } => None,
        };
        self.machine_unreachable(env.as_deref())
    }

    fn shows_machine(&self, env: &str) -> bool {
        self.sessions
            .projects()
            .iter()
            .any(|project| project.env.as_deref() == Some(env))
    }

    pub(super) fn saved_lists(&self, env: &str) -> SavedLists {
        let local = env == LOCAL_KEY;
        let lists = self
            .sessions
            .projects()
            .iter()
            .filter(|project| match &project.env {
                Some(owner) => owner == env,
                None => local,
            })
            .map(|project| SavedList {
                project_id: project.id.clone(),
                build: self
                    .remote_lists
                    .held
                    .get(&project.id)
                    .and_then(HeldSessions::build),
                rows: project.rows.clone(),
                folders: project.folders.clone(),
                pins: project.pins.clone(),
            })
            .collect();
        let (environment_id, projects) = if local {
            (
                self.environment_id.clone(),
                self.remote_lists.local_projects.clone(),
            )
        } else {
            (
                None,
                self.remote_lists
                    .projects
                    .get(env)
                    .cloned()
                    .unwrap_or_default(),
            )
        };
        SavedLists {
            version: SAVED_LISTS_VERSION,
            environment_id,
            projects,
            lists,
        }
    }

    pub(super) fn save_remote_lists(&mut self, env: &str, cx: &mut Context<Self>) {
        let Some(directory) = directory(cx) else {
            return;
        };
        if self.remote_lists.due.contains_key(env) {
            return;
        }
        let saved = env.to_owned();
        let due = cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(DISK_WRITE_DELAY).await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.remote_lists.due.remove(&saved);
                if let Some(again) = workspace.remote_lists.writing.get_mut(&saved) {
                    *again = true;
                    return;
                }
                workspace.remote_lists.writing.insert(saved.clone(), false);
                workspace.write_remote_lists(saved, directory, cx);
            });
        });
        self.remote_lists.due.insert(env.to_owned(), due);
    }

    fn write_remote_lists(&mut self, env: String, directory: PathBuf, cx: &mut Context<Self>) {
        let path = if env == LOCAL_KEY {
            Ok(local_file(&directory))
        } else {
            file(&directory, &env)
        };
        let path = match path {
            Ok(path) => path,
            Err(problem) => {
                self.remote_lists.writing.remove(&env);
                return self.report(problem);
            }
        };
        let saved = self.saved_lists(&env);
        let written = cx.background_spawn(async move {
            let written = write(&directory, &path, &saved);
            (directory, path, written)
        });
        cx.spawn(async move |workspace, cx| {
            let (directory, path, written) = written.await;
            let _ = workspace.update(cx, |workspace, cx| {
                match workspace.remote_lists.writing.remove(&env) {
                    Some(again) => {
                        workspace.wrote_remote_lists(&env, &path, written, cx);
                        if again {
                            workspace.remote_lists.writing.insert(env.clone(), false);
                            workspace.write_remote_lists(env, directory, cx);
                        }
                    }
                    None if env == LOCAL_KEY => {
                        workspace.wrote_remote_lists(&env, &path, written, cx)
                    }
                    None => workspace.delete_remote_lists(path, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn wrote_remote_lists(
        &mut self,
        env: &str,
        path: &Path,
        written: Result<(), WriteFailure>,
        cx: &mut Context<Self>,
    ) {
        let key = remote_lists_key(env);
        match written {
            Ok(()) => self.saved(&key, cx),
            Err(failure) => self.save_failed(
                super::machine_states::storage::SaveFailure {
                    key,
                    title: "Couldn’t save machine lists".into(),
                    name: "Saved machine lists".into(),
                    reason: failure.reason,
                    path: Some(path.display().to_string()),
                    storage_full: failure.storage_full,
                },
                cx,
            ),
        }
    }

    fn delete_remote_lists(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let removed = cx.background_spawn(async move { remove(&path) });
        cx.spawn(async move |workspace, cx| {
            if let Err(problem) = removed.await {
                let _ = workspace.update(cx, |workspace, _| workspace.report(problem));
            }
        })
        .detach();
    }

    pub(super) fn sync_remote_lists(&mut self, peers: &[Peer], cx: &mut Context<Self>) {
        let Some(directory) = directory(cx) else {
            return;
        };
        let kept = peers
            .iter()
            .filter(|peer| peer.paired())
            .map(|peer| peer.environment_id.clone())
            .chain(
                self.machine_rows
                    .iter()
                    .map(|row| row.environment_id.clone()),
            )
            .collect::<HashSet<_>>();
        for env in &kept {
            if self.remotes.contains_key(env)
                || self.remote_lists.read.contains(env)
                || self.shows_machine(env)
            {
                continue;
            }
            self.remote_lists.read.insert(env.clone());
            self.read_remote_lists(env.clone(), &directory, cx);
        }
        let peers_listed = self.remote_lists.peers_listed
            || cx
                .try_global::<crate::machine_services::MachineServices>()
                .is_none();
        if !peers_listed || !self.remote_lists.machines_listed {
            return;
        }
        let shown = self
            .sessions
            .projects()
            .iter()
            .filter_map(|project| project.env.clone())
            .chain(self.remote_lists.read.iter().cloned())
            .chain(self.remote_lists.projects.keys().cloned())
            .filter(|env| !kept.contains(env))
            .collect::<HashSet<_>>();
        for env in shown {
            self.forget_remote_lists(&env, &directory, cx);
        }
        if !std::mem::replace(&mut self.remote_lists.swept, true) {
            self.sweep_remote_lists(directory, kept, cx);
        }
    }

    fn read_remote_lists(&mut self, env: String, directory: &Path, cx: &mut Context<Self>) {
        let path = match file(directory, &env) {
            Ok(path) => path,
            Err(problem) => return self.report(problem),
        };
        let read = cx.background_spawn(async move { read(&path) });
        cx.spawn(async move |workspace, cx| {
            let read = read.await;
            let _ = workspace.update(cx, |workspace, cx| match read {
                Ok(Some(saved)) => workspace.restore_remote_lists(&env, saved, cx),
                Ok(None) => {}
                Err(problem) => workspace.report(problem),
            });
        })
        .detach();
    }

    fn restore_remote_lists(&mut self, env: &str, saved: SavedLists, cx: &mut Context<Self>) {
        if !self.remote_lists.read.contains(env)
            || self.remotes.contains_key(env)
            || self.shows_machine(env)
        {
            return;
        }
        self.set_projects(Some(env), saved.projects, cx);
        for list in saved.lists {
            let id = list.project_id;
            let held = list
                .rows
                .iter()
                .map(|row| (unscoped(&row.id).1, row.revision));
            self.remote_lists
                .held
                .insert(id.clone(), HeldSessions::seeded(list.build, held));
            let restored = self
                .sessions
                .apply_snapshot(&id, SessionsListSnapshot::List(list.rows))
                .and_then(|()| {
                    self.sessions.apply_folders(
                        &id,
                        FoldersState {
                            revision: 0,
                            folders: list.folders,
                        },
                    )
                })
                .and_then(|()| {
                    self.sessions.apply_pins(
                        &id,
                        PinsView {
                            project_id: id.clone(),
                            session_ids: list.pins,
                        },
                    )
                });
            if let Err(problem) = restored {
                self.report(problem);
            }
        }
        self.refresh_rail(cx);
        cx.notify();
    }

    pub(super) fn forget_remote_lists(
        &mut self,
        env: &str,
        directory: &Path,
        cx: &mut Context<Self>,
    ) {
        self.saved(&remote_lists_key(env), cx);
        if self.shows_machine(env) {
            self.set_projects(Some(env), Vec::new(), cx);
        }
        self.remote_lists.read.remove(env);
        self.remote_lists.projects.remove(env);
        self.remote_lists.due.remove(env);
        self.remote_lists.writing.remove(env);
        self.remote_lists
            .held
            .retain(|id, _| unscoped(id).0.as_deref() != Some(env));
        match file(directory, env) {
            Ok(path) => self.delete_remote_lists(path, cx),
            Err(problem) => self.report(problem),
        }
        self.refresh_rail(cx);
    }

    fn sweep_remote_lists(
        &mut self,
        directory: PathBuf,
        kept: HashSet<String>,
        cx: &mut Context<Self>,
    ) {
        let swept = cx.background_spawn(async move { sweep(&directory, &kept) });
        cx.spawn(async move |workspace, cx| {
            let problems = swept.await;
            let _ = workspace.update(cx, |workspace, _| {
                for problem in problems {
                    workspace.report(problem);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "remote_lists_tests.rs"]
mod tests;
