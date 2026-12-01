use std::collections::HashMap;

use gpui::{App, Context, Entity, Global, Task};
use minicode_connection::minicode_protocol::checkpoints::{
    CheckpointFile, CheckpointLocation, CheckpointStatus, CheckpointsStatus,
};

use super::SessionOverview;
use crate::scope::unscoped;
use crate::session_review::work_cwd;
use crate::session_view::SessionView;

#[derive(Default)]
struct ReadChanges(HashMap<String, Vec<CheckpointFile>>);

impl Global for ReadChanges {}

pub(crate) fn store_changes(row_id: String, files: Vec<CheckpointFile>, cx: &mut App) {
    cx.default_global::<ReadChanges>().0.insert(row_id, files);
}

pub fn changed_files(view: &SessionView, cx: &App) -> (String, Vec<CheckpointFile>) {
    let Some(host) = view.live().value() else {
        return (String::new(), Vec::new());
    };
    let cwd = work_cwd(host).to_owned();
    if unscoped(view.row_id()).0.is_some() {
        return (cwd, Vec::new());
    }
    let files = cx
        .try_global::<ReadChanges>()
        .and_then(|read| read.0.get(view.row_id()).cloned())
        .or_else(|| host.checkpoint.as_ref().map(|status| status.files.clone()))
        .unwrap_or_default();
    (cwd, files)
}

#[derive(PartialEq)]
struct Wanted {
    row_id: String,
    cwd: String,
    checkpoint: Option<CheckpointStatus>,
}

#[derive(Default)]
pub struct ChangesRead {
    wanted: Option<Wanted>,
    _reading: Option<Task<()>>,
}

impl ChangesRead {
    pub fn sync(&mut self, view: &Entity<SessionView>, cx: &mut Context<SessionOverview>) {
        let session = view.read(cx);
        let Some(host) = session.live().value() else {
            return;
        };
        let (env, session_id) = unscoped(session.row_id());
        let cwd = work_cwd(host).to_owned();
        if env.is_some() || cwd.is_empty() || cwd == "~" {
            return;
        }
        let wanted = Wanted {
            row_id: session.row_id().to_owned(),
            cwd: cwd.clone(),
            checkpoint: host.checkpoint.clone(),
        };
        if self.wanted.as_ref() == Some(&wanted) {
            return;
        }
        let request = session.machine().request::<CheckpointsStatus>(
            CheckpointLocation {
                session_id,
                cwd,
                app: None,
            },
            cx,
        );
        let row_id = wanted.row_id.clone();
        self.wanted = Some(wanted);
        let view = view.downgrade();
        self._reading = Some(cx.spawn(async move |overview, cx| {
            let result = request.await;
            let _closed = overview.update(cx, |overview, cx| {
                match result {
                    Ok(status) => {
                        cx.default_global::<ReadChanges>()
                            .0
                            .insert(row_id, status.files);
                    }
                    Err(error) => {
                        overview.error =
                            Some(format!("Couldn't read this session's changes: {error}"));
                    }
                }
                if overview.open {
                    cx.notify();
                }
            });
            let _closed = view.update(cx, |_, cx| cx.notify());
        }));
    }
}
