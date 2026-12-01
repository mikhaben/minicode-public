use gpui::{AsyncWindowContext, PromptLevel, WeakEntity};

use super::Workspace;
use super::session_menu::{DISCARD_NO, DISCARD_YES};
use crate::files::saver::AutosaveHold;

pub(super) async fn discard_unsaved(
    workspace: &WeakEntity<Workspace>,
    id: &str,
    question: &'static str,
    cx: &mut AsyncWindowContext,
) -> Option<Vec<AutosaveHold>> {
    let unsaved = workspace
        .read_with(cx, |workspace, cx| workspace.closes_unsaved(id, cx))
        .unwrap_or(false);
    if !unsaved {
        return Some(Vec::new());
    }
    let paused = workspace
        .update(cx, |workspace, cx| workspace.hold_automatic_saves(cx))
        .ok()?;
    let answer = cx
        .update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Minicode",
                Some(question),
                &[DISCARD_YES, DISCARD_NO],
                cx,
            )
        })
        .ok()?;
    (answer.await == Ok(0)).then_some(paused)
}
