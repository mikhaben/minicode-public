use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;

use gpui::{App, AppContext, Context, Global};
use minicode_connection::link::{HeldSessions, MachineStatus};

use super::Workspace;
use super::remote_lists::{SavedLists, directory_in, local_file, read_kept};
use crate::scope::{Scope, unscoped};
use crate::sessions::{CachedList, ProjectLook, ProjectRef};

const SETTINGS_CACHE_DIR: &str = "cache";

type Read = Result<Option<SavedLists>, String>;

pub struct LocalListsAhead(mpsc::Receiver<Read>);

impl Global for LocalListsAhead {}

pub fn read_ahead(data_root: &Path) -> Option<LocalListsAhead> {
    let path = local_file(&directory_in(&data_root.join(SETTINGS_CACHE_DIR))?);
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read_kept(&path));
    });
    Some(LocalListsAhead(receiver))
}

pub(super) struct LocalSeeds {
    environment_id: Option<String>,
    held: HashMap<String, HeldSessions>,
}

impl Workspace {
    pub(super) fn take_local_lists_ahead(&mut self, cx: &mut Context<Self>) {
        if !cx.has_global::<LocalListsAhead>() {
            return;
        }
        let LocalListsAhead(receiver) = cx.remove_global::<LocalListsAhead>();
        match receiver.try_recv() {
            Ok(read) => self.restore_local_lists(read, cx),
            Err(mpsc::TryRecvError::Disconnected) => {}
            Err(mpsc::TryRecvError::Empty) => {
                let read = cx.background_spawn(async move { receiver.recv().ok() });
                self._loading.push(cx.spawn(async move |workspace, cx| {
                    if let Some(read) = read.await {
                        let _ = workspace
                            .update(cx, |workspace, cx| workspace.restore_local_lists(read, cx));
                    }
                }));
            }
        }
    }

    pub(super) fn restore_local_lists(&mut self, read: Read, cx: &mut Context<Self>) {
        let saved = match read {
            Ok(Some(saved)) => saved,
            Ok(None) => return,
            Err(problem) => {
                eprintln!("{problem}");
                return;
            }
        };
        if self.sessions.projects_listed() {
            return;
        }
        let scope = Scope { env: None };
        for project in &saved.projects {
            if let Some(key) = &project.repository_key {
                self.sessions
                    .repository_keys
                    .insert(scope.path(&project.cwd), key.clone());
            }
        }
        let projects = saved
            .projects
            .into_iter()
            .map(|project| scope.project(project))
            .map(|project| ProjectRef {
                look: ProjectLook::of(&project),
                id: project.id,
                cwd: project.cwd,
                listed: !project.unlisted && !project.archived,
            })
            .collect();
        let mut held = HashMap::new();
        let lists = saved
            .lists
            .into_iter()
            .filter(|list| unscoped(&list.project_id).0.is_none())
            .map(|list| {
                let revisions = list.rows.iter().map(|row| (row.id.clone(), row.revision));
                held.insert(
                    list.project_id.clone(),
                    HeldSessions::seeded(list.build, revisions),
                );
                CachedList {
                    project_id: list.project_id,
                    rows: list.rows,
                    folders: list.folders,
                    pins: list.pins,
                }
            })
            .collect();
        self.sessions.seed_cached(projects, lists);
        self.remote_lists.local_seeds = Some(LocalSeeds {
            environment_id: saved.environment_id,
            held,
        });
        self.refresh_rail(cx);
        cx.notify();
    }

    pub(super) fn adopt_local_seeds(&mut self, cx: &App) {
        let Some(seeds) = self.remote_lists.local_seeds.take() else {
            return;
        };
        let serving = match self.machine.as_ref().and_then(|machine| machine.status(cx)) {
            Some(MachineStatus::Open { welcome }) => Some(welcome.environment_id.clone()),
            _ => None,
        };
        if seeds.environment_id.is_none() || seeds.environment_id != serving {
            return;
        }
        for (project_id, held) in seeds.held {
            self.remote_lists.held.entry(project_id).or_insert(held);
        }
    }
}
