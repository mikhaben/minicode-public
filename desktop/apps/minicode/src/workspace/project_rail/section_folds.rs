use gpui::AnyElement;
use minicode_app_client::rules::navigator::SessionSort;

use super::*;

const SLOTS: [(&str, &str); 2] = [
    ("pinned", "monocode.pinnedSessionsCollapsed"),
    ("reminders", "monocode.reminderSessionsCollapsed"),
];

impl Workspace {
    fn project_folds(&self) -> Vec<(String, bool)> {
        self.rail_items
            .iter()
            .filter_map(|item| match (&item.key, &item.item) {
                (
                    crate::rail::RailKey::Header(section),
                    crate::rail::Item::Header {
                        kind: crate::rail::SectionKind::Project { .. },
                        expanded,
                        ..
                    },
                ) => Some((section.clone(), *expanded)),
                _ => None,
            })
            .collect()
    }

    pub(in crate::workspace) fn fold_projects_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let folds = self.project_folds();
        (self.narrow.sort == SessionSort::Project && !folds.is_empty()).then(|| {
            crate::rail::fold_projects_button(folds.iter().all(|(_, expanded)| !expanded), cx)
        })
    }

    pub(in crate::workspace) fn header_buttons(
        &self,
        theme: &minicode_theme::Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if let Some(actions) = self.selection_buttons(cx) {
            return actions;
        }
        let fold = self.fold_projects_button(cx);
        crate::rail::narrow_buttons(&self.narrow, fold, theme, cx)
    }

    pub fn fold_all_projects(&mut self, cx: &mut Context<Self>) {
        let folds = self.project_folds();
        let unfold = folds.iter().all(|(_, expanded)| !expanded);
        for (section, _) in folds {
            if unfold {
                self.folded.remove(&section);
            } else {
                self.folded.insert(section);
            }
        }
        self.save_section_folds(cx);
        self.refresh_rail(cx);
        cx.notify();
    }

    pub(in crate::workspace) fn restore_section_folds(&mut self, cx: &App) {
        let cwd = self
            .tree_root(cx)
            .filter(|cwd| !cwd.is_empty() && cwd != "~");
        if self.projects_ui.fold_cwd.as_ref() == Some(&cwd) {
            return;
        }
        self.projects_ui.fold_cwd = Some(cwd.clone());
        for (section, slot) in SLOTS {
            let collapsed = self
                .settings
                .get(slot)
                .and_then(|raw| serde_json::from_str::<BTreeMap<String, bool>>(raw).ok())
                .and_then(|map| cwd.as_ref().and_then(|cwd| map.get(path_key(cwd)).copied()))
                .unwrap_or(false);
            if collapsed {
                self.folded.insert(section.into());
            } else {
                self.folded.remove(section);
            }
        }
    }

    pub(in crate::workspace) fn save_section_folds(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self
            .tree_root(cx)
            .filter(|cwd| !cwd.is_empty() && cwd != "~")
        else {
            return;
        };
        for (section, slot) in SLOTS {
            let folded = self.folded.contains(section);
            let saved = self.settings.update(slot, |raw| {
                let mut map = raw
                    .and_then(|raw| serde_json::from_str::<BTreeMap<String, bool>>(raw).ok())
                    .unwrap_or_default();
                if folded {
                    map.insert(path_key(&cwd).to_owned(), true);
                } else {
                    map.remove(path_key(&cwd));
                }
                serde_json::to_string(&map).expect("a boolean map is serializable")
            });
            self.device_saved(saved, cx);
        }
    }
}
