use gpui::{AsyncApp, Context};
use minicode_app_client::rules::editor_preflight::is_equal_or_inside;
use minicode_connection::minicode_protocol::sessions::{SessionDeleteParams, SessionsDelete};

use super::{WorktreesPage, check_remove, project_id, remove};
use crate::machine::Machine;
use crate::source_control::problem;

pub const SESSIONS_KEPT_WORKTREE: &str =
    "Some sessions could not be deleted, so the worktree was kept.";
pub const SESSIONS_DELETED_WORKTREE_KEPT: &str =
    "The sessions were deleted, but the worktree was kept.";

async fn delete_sessions(
    machine: &Machine,
    cwd: String,
    sessions: Vec<String>,
    cx: &AsyncApp,
) -> Result<(), String> {
    let project_id = project_id(machine, cwd, cx).await?;
    for session_id in sessions {
        let request = cx.update(|cx| {
            machine.request::<SessionsDelete>(
                SessionDeleteParams {
                    project_id: project_id.clone(),
                    session_id,
                    app: None,
                },
                cx,
            )
        });
        let deleted = request.await.map_err(problem)?;
        if !deleted.deleted {
            return Err(SESSIONS_KEPT_WORKTREE.to_owned());
        }
    }
    Ok(())
}

impl WorktreesPage {
    pub fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(deleting) = &mut self.deleting else {
            return;
        };
        if deleting.busy {
            return;
        }
        deleting.busy = true;
        deleting.error = None;
        let path = deleting.tree.path.clone();
        let sessions = if deleting.delete_sessions {
            deleting.tree.session_ids.clone()
        } else {
            Vec::new()
        };
        let keep_sessions = !deleting.delete_sessions;
        let main = self
            .data
            .as_ref()
            .and_then(|data| data.worktrees.iter().find(|tree| tree.is_main))
            .map(|tree| tree.path.clone());
        let (machine, project) = (self.machine.clone(), self.project.clone());
        let check = check_remove(machine.clone(), project.clone(), path.clone(), true, cx);
        cx.spawn(async move |page, cx| {
            if let Err(error) = check.await {
                let _ = page.update(cx, |page, cx| {
                    if let Some(deleting) = &mut page.deleting {
                        deleting.busy = false;
                        deleting.error = Some(error);
                    }
                    cx.notify();
                });
                return;
            }
            let deleted = !sessions.is_empty();
            let result = match delete_sessions(&machine, project.clone(), sessions, cx).await {
                Err(error) => Err(error),
                Ok(()) => {
                    let removal = cx.update(|cx| {
                        remove(machine, project, path.clone(), true, keep_sessions, cx)
                    });
                    removal.await.map_err(|error| match deleted {
                        true => format!("{SESSIONS_DELETED_WORKTREE_KEPT} {error}"),
                        false => error,
                    })
                }
            };
            let _ = page.update(cx, |page, cx| {
                match result {
                    Ok(removal) => {
                        page.deleting = None;
                        let main = removal.project_cwd.or(main);
                        match main.filter(|_| is_equal_or_inside(&page.project, &path)) {
                            Some(main) => page.select_project(main, cx),
                            None => page.refresh(cx),
                        }
                    }
                    Err(error) if deleted => {
                        page.deleting = None;
                        page.error = Some(error);
                        page.refresh(cx);
                    }
                    Err(error) => {
                        if let Some(deleting) = &mut page.deleting {
                            deleting.busy = false;
                            deleting.error = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
