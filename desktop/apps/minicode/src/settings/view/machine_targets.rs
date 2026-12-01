use super::*;
use minicode_connection::machines::MachineId;

impl SettingsView {
    pub fn set_machine_targets(&mut self, targets: Vec<SettingsTarget>, cx: &mut Context<Self>) {
        let previous = self
            .targets
            .get(self.selected)
            .map(|target| (target.machine.id.clone(), target.name.clone()));
        self.targets = targets;
        self.selected = previous
            .as_ref()
            .and_then(|(id, _)| {
                self.targets
                    .iter()
                    .position(|target| target.machine.id == *id)
            })
            .unwrap_or(0);
        if let Some((id, name)) = previous
            && !self.targets.iter().any(|target| target.machine.id == id)
        {
            self.select(self.page.clone(), cx);
            self.error = Some(format!(
                "{name} is no longer available. Showing {}.",
                self.targets
                    .get(self.selected)
                    .map_or("this computer", |target| target.name.as_str())
            ));
        }
        let mut context = self.remaining_context.clone();
        context.notification_names = self
            .targets
            .iter()
            .filter(|target| target.machine.id != MachineId::local())
            .map(|target| (target.machine.id.0.clone(), target.name.clone()))
            .collect();
        self.configure_remaining(context, false, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::runtime::SettingsRuntime;
    use gpui::{AppContext, TestAppContext};

    #[gpui::test]
    fn renamed_machine_targets_refresh_notification_origins(cx: &mut TestAppContext) {
        let fixture = crate::settings::flow_tests::Fixture::new(cx);
        let runtime = cx.read(|cx| cx.global::<SettingsRuntime>().clone());
        let mut remote = fixture.machine.clone();
        remote.id = MachineId("boreal".into());
        let view = cx.new(|cx| {
            SettingsView::new(
                vec![SettingsTarget {
                    name: "This Mac".into(),
                    machine: fixture.machine.clone(),
                }],
                runtime.store,
                runtime.shortcuts,
                cx,
            )
        });
        view.update(cx, |view, cx| {
            view.set_machine_targets(
                vec![
                    SettingsTarget {
                        name: "This Mac".into(),
                        machine: fixture.machine.clone(),
                    },
                    SettingsTarget {
                        name: "Boreal Studio".into(),
                        machine: remote,
                    },
                ],
                cx,
            );
            assert_eq!(
                view.remaining_context
                    .notification_names
                    .get("boreal")
                    .map(String::as_str),
                Some("Boreal Studio"),
                "an open notification page keeps the renamed machine's origin"
            );
        });
    }
}
