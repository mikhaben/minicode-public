use gpui::{Context, Window};
use minicode_editor::Revision;

use super::Workspace;
use crate::files::saver::AutosaveHold;
use crate::window::state::{KEY, stored_with};

impl Workspace {
    pub fn persist_window(
        &mut self,
        label: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.persist_decks(cx)?;
        let bounds = window.window_bounds();
        Ok(self
            .settings
            .update(KEY, |text| stored_with(text, label, bounds))?)
    }

    pub fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        self.window_hooks = vec![
            cx.on_focus_lost(window, |workspace, window, cx| {
                window.focus(&workspace.focus, cx)
            }),
            cx.observe_window_activation(window, |workspace, window, cx| {
                if window.is_window_active() {
                    crate::window::activated(window.window_handle(), cx);
                    crate::source_control::resource::resume_all(cx);
                } else {
                    workspace.menu_bar.window_blurred();
                }
            }),
        ];
        let escape_stop = self.escape_stop_hooks(window, cx);
        self.window_hooks.extend(escape_stop);
    }

    pub fn has_unsaved_files(&self, cx: &gpui::App) -> bool {
        self.editors
            .values()
            .any(|(pane, _)| pane.read(cx).is_dirty(cx))
    }

    pub fn hold_automatic_saves(&self, cx: &mut gpui::App) -> Vec<AutosaveHold> {
        let savers = self
            .editors
            .values()
            .filter_map(|(pane, _)| pane.read(cx).saver().cloned())
            .collect::<Vec<_>>();
        savers
            .into_iter()
            .map(|saver| saver.update(cx, |saver, cx| saver.hold_automatic_saves(cx)))
            .collect()
    }

    pub fn never_resume_autosave(&mut self, paused: Vec<AutosaveHold>) {
        self.discarded_autosave.extend(paused);
    }

    pub fn unsaved_revisions(&self, cx: &gpui::App) -> Vec<(gpui::EntityId, Revision)> {
        self.editors
            .values()
            .filter(|(pane, _)| pane.read(cx).is_dirty(cx))
            .filter_map(|(pane, _)| {
                let editor = pane.read(cx).editor()?;
                Some((editor.entity_id(), editor.read(cx).model().revision()))
            })
            .collect()
    }
}
