use super::*;
use crate::terminal_footer::{Action, TerminalFooter};

impl Workspace {
    pub(super) fn new_terminal_footer(cx: &mut Context<Self>) -> Entity<TerminalFooter> {
        let workspace = cx.weak_entity();
        cx.new(|cx| {
            TerminalFooter::new(
                Rc::new(move |action, window, cx| {
                    let _ = workspace.update(cx, |workspace, cx| match action {
                        Action::NewTerminal => workspace.open_terminal(None, window, cx),
                        Action::ToggleTerminal(id) => {
                            if let Some(id) = id {
                                let shown = workspace
                                    .terminals
                                    .read(cx)
                                    .dock()
                                    .is_some_and(|dock| dock.open);
                                if shown {
                                    workspace
                                        .terminals
                                        .update(cx, |terminals, cx| terminals.hide(cx));
                                } else {
                                    if workspace.terminals.read(cx).shown().is_none() {
                                        workspace.toggle_terminals(window, cx);
                                    }
                                    workspace.terminals.update(cx, |terminals, cx| {
                                        terminals.select(&id, window, cx)
                                    });
                                }
                            } else {
                                workspace.toggle_terminals(window, cx);
                            }
                        }
                    });
                }),
                cx,
            )
        })
    }

    pub(super) fn sync_terminal_footer(&mut self, cx: &mut Context<Self>) {
        let row_id = self.decks.active_session().map(str::to_owned).or_else(|| {
            let source = self.decks.active_file()?.subagent.as_ref()?;
            Some(
                crate::scope::Scope {
                    env: source.env.clone(),
                }
                .id(&source.session_id),
            )
        });
        let session = row_id
            .as_ref()
            .and_then(|id| self.sessions.rows().find(|row| row.id == *id))
            .cloned();
        let env = session
            .as_ref()
            .and_then(|session| host_path(&session.cwd).0)
            .or_else(|| self.tree_env(cx));
        let machine = self.machine_of(env.as_deref());
        let available = machine.as_ref().is_some_and(|machine| {
            matches!(
                machine.status(cx),
                Some(minicode_connection::link::MachineStatus::Open { .. })
            )
        });
        let terminals = self.terminals.read(cx);
        let dock = terminals.dock();
        let running = dock
            .map(|dock| {
                minicode_app_client::rules::terminal_tabs::list_running_terminals(&dock.pane.files)
            })
            .unwrap_or_default();
        let open = dock.is_some_and(|dock| dock.open);
        let active = dock.is_some_and(|dock| !dock.pane.files.is_empty());
        let live = self.open.clone().or_else(|| {
            row_id
                .as_ref()
                .and_then(|id| self.views.get(id).map(|(view, _)| view.clone()))
        });
        let composer = live
            .as_ref()
            .map(|view| view.read(cx).composer().clone())
            .or_else(|| {
                let shell = row_id.as_deref()?;
                Some(self.new_sessions.get(shell)?.0.read(cx).composer().clone())
            });
        self.terminal_footer.update(cx, |footer, cx| {
            footer.set_terminals(running, open, active, available, cx);
        });
        if let Some(composer) = composer {
            let footer = self.terminal_footer.clone();
            composer.update(cx, |composer, cx| composer.show_status(footer, cx));
        }
    }
}
