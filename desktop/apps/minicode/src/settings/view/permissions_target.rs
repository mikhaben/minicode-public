use super::*;
use minicode_connection::machines::MachineId;
use minicode_connection::minicode_protocol::backend::{BackendDescribe, NoParams, Platform};

impl SettingsView {
    pub(super) fn picker_choices(&self) -> Vec<usize> {
        let permissions = self.page.as_ref() == "permissions";
        (0..self.targets.len())
            .filter(|index| !permissions || self.is_mac(*index))
            .collect()
    }

    fn is_mac(&self, index: usize) -> bool {
        self.platforms.get(&self.targets[index].machine.id) == Some(&Platform::Darwin)
    }

    pub(super) fn prefer_a_mac(&mut self) {
        let known_elsewhere = self
            .targets
            .get(self.selected)
            .and_then(|target| self.platforms.get(&target.machine.id))
            .is_some_and(|platform| *platform != Platform::Darwin);
        if !known_elsewhere {
            return;
        }
        if let Some(mac) = (0..self.targets.len()).find(|index| self.is_mac(*index)) {
            self.selected = mac;
        }
    }

    pub(super) fn describe_targets(&mut self, cx: &mut Context<Self>) {
        let unknown = self
            .targets
            .iter()
            .filter(|target| !self.platforms.contains_key(&target.machine.id))
            .map(|target| target.machine.clone())
            .collect::<Vec<_>>();
        if unknown.is_empty() {
            return;
        }
        self._describing = unknown
            .into_iter()
            .map(|machine| {
                let request = machine.request::<BackendDescribe>(NoParams {}, cx);
                cx.spawn(async move |view, cx| {
                    let Ok(description) = request.await else {
                        return;
                    };
                    let _ = view.update(cx, |view, cx| {
                        view.platforms.insert(machine.id, description.platform);
                        if view.page.as_ref() != "permissions" {
                            return;
                        }
                        let selected = view.selected;
                        view.prefer_a_mac();
                        if view.selected != selected {
                            view.select("permissions".into(), cx);
                        }
                        cx.notify();
                    });
                })
            })
            .collect();
    }

    pub fn select_permissions(&mut self, machine: &MachineId, cx: &mut Context<Self>) {
        let Some(index) = self
            .targets
            .iter()
            .position(|target| target.machine.id == *machine)
        else {
            self.error = Some(format!(
                "Permissions machine {} is no longer available. Select another machine.",
                machine.0
            ));
            cx.notify();
            return;
        };
        self.selected = index;
        self.select("permissions".into(), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, TestAppContext};
    use minicode_connection::machines::Machines;

    #[gpui::test]
    fn permissions_select_the_source_machine_without_making_it_the_topology_primary(
        cx: &mut TestAppContext,
    ) {
        let root = tempfile::tempdir().expect("isolated permissions target");
        cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
        let runtime = minicode_connection::runtime().expect("synthetic runtime");
        let machines =
            cx.new(|_| Machines::new(runtime.handle().clone(), crate::app::client_options()));
        let settings = cx.read(|cx| {
            cx.global::<super::super::super::runtime::SettingsRuntime>()
                .clone()
        });
        let view = cx.new(|cx| {
            SettingsView::new(
                [MachineId::local(), MachineId("remote".into())]
                    .into_iter()
                    .map(|id| SettingsTarget {
                        name: id.0.clone(),
                        machine: Machine {
                            machines: machines.clone(),
                            id,
                        },
                    })
                    .collect(),
                settings.store,
                settings.shortcuts,
                cx,
            )
        });
        view.update(cx, |view, cx| {
            view.select_permissions(&MachineId("remote".into()), cx);
            assert_eq!(
                view.targets[view.selected].machine.id,
                MachineId("remote".into())
            );
            assert_eq!(view.targets[0].machine.id, MachineId::local());
            assert_eq!(view.page.as_ref(), "permissions");
            assert!(view.panel.is_some());
            view.select_permissions(&MachineId("removed".into()), cx);
            assert_eq!(
                view.targets[view.selected].machine.id,
                MachineId("remote".into())
            );
            assert!(
                view.error
                    .as_deref()
                    .is_some_and(|error| error.contains("removed"))
            );
        });
    }
}

#[cfg(test)]
mod mac_tests {
    use super::*;
    use gpui::TestAppContext;
    use minicode_ui::locator::{Find, Target};

    #[gpui::test]
    fn the_permissions_machine_menu_lists_only_macs(cx: &mut TestAppContext) {
        let fixture = crate::settings::flow_tests::Fixture::new(cx);
        cx.update(minicode_ui::locator::start_locating);
        let runtime = cx.read(|cx| {
            cx.global::<super::super::super::runtime::SettingsRuntime>()
                .clone()
        });
        let linux = cx.update(|cx| fixture.machine.bridged("mock-remote", cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            window.activate_window();
            let mut view = SettingsView::new(
                vec![
                    SettingsTarget {
                        name: "Synthetic Mac".into(),
                        machine: fixture.machine.clone(),
                    },
                    SettingsTarget {
                        name: "Synthetic Linux".into(),
                        machine: linux,
                    },
                ],
                runtime.store,
                runtime.shortcuts,
                cx,
            );
            view.selected = 1;
            view
        });
        cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
        cx.simulate_a11y_activation();
        crate::settings::view::control_tests::click(cx, "Permissions");
        crate::settings::flow_tests::until(cx, "both machines described", |cx| {
            view.read(cx).platforms.len() == 2
        });
        view.read_with(cx, |view, _| assert_eq!(view.selected, 0));
        minicode_launch::testing::render_frame(cx);
        assert!(
            minicode_launch::testing::locate(
                cx,
                &Find::Id("settings-machine".into()),
                Some(Target::Press),
            )
            .is_none(),
            "a Linux machine is no Permissions choice"
        );
        crate::settings::view::control_tests::click(cx, "Providers");
        assert!(
            minicode_launch::testing::locate(
                cx,
                &Find::Id("settings-machine".into()),
                Some(Target::Press),
            )
            .is_some(),
            "other pages still offer the Linux machine"
        );
    }
}
