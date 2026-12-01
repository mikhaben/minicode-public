use gpui::{Context, Window};
use minicode_connection::machines::MachineId;

use super::Workspace;

impl Workspace {
    pub(super) fn open_permissions(
        &mut self,
        machine: &MachineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
        if let Some(settings) = &self.settings_view {
            settings.update(cx, |settings, cx| settings.select_permissions(machine, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{AppContext, TestAppContext};
    use minicode_connection::machines::{MachineId, Machines};

    use super::super::Workspace;
    use crate::composer::Composer;
    use crate::device::DeviceSettings;
    use crate::drafts::DraftKey;
    use crate::machine::Machine;
    use crate::session_view::SessionView;

    #[gpui::test]
    fn the_start_timeout_permissions_action_reaches_the_permissions_page(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().expect("isolated permissions route");
        let runtime = minicode_connection::runtime().expect("synthetic runtime");
        cx.update(|cx| {
            minicode_ui::locator::start_locating(cx);
            crate::settings::runtime::init(root.path(), cx);
        });
        let (workspace, cx) = cx.add_window_view(|window, cx| {
            let machines =
                cx.new(|_| Machines::new(runtime.handle().clone(), crate::app::client_options()));
            let machine = Machine {
                machines,
                id: MachineId::local(),
            };
            let composer = cx.new(|cx| Composer::new(None, false, machine.clone(), cx));
            let view = cx.new(|cx| {
                SessionView::new(
                    DraftKey {
                        environment_id: "local".into(),
                        session_id: "timed-out".into(),
                    },
                    "timed-out".into(),
                    composer,
                    machine.clone(),
                    Rc::new(crate::listing::Clock::system()),
                    cx,
                )
            });
            cx.subscribe_in(
                &view,
                window,
                |workspace: &mut Workspace, _, event, window, cx| {
                    workspace.session_event(event, window, cx);
                },
            )
            .detach();
            let mut workspace = Workspace::new(
                Some(machine),
                DeviceSettings::load(root.path()),
                None,
                None,
                false,
                cx,
            );
            workspace.open = Some(view);
            workspace
        });
        let action = workspace.update(cx, |workspace, cx| {
            workspace
                .open
                .as_ref()
                .expect("source session")
                .update(cx, |view, cx| view.reply_actions(cx).open_permissions)
        });
        cx.update(|window, cx| action(window, cx));
        cx.run_until_parked();
        assert!(workspace.read_with(cx, |workspace, _| workspace.settings_view.is_some()));
        assert!(
            minicode_launch::testing::locate(
                cx,
                &minicode_ui::locator::Find::Id("retry-permissions".into()),
                None,
            )
            .is_some()
        );
    }
}
