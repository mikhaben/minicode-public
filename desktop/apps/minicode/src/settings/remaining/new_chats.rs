#[cfg(test)]
#[path = "new_chats_tests.rs"]
mod tests;

use super::data::Data;
use crate::fallback_chain::{FallbackChain, FallbackChanged};
use crate::model_picker::{ModelPicker, ModelPickerEvent};
use gpui::{
    AppContext, Context, Entity, IntoElement, Render, Subscription, Window, div, prelude::*, px,
};
use minicode_app_client::rules::{
    catalog::HARNESSES,
    models,
    settings::{auto_archive_choices, auto_archive_label},
};
use minicode_connection::minicode_protocol::{
    HarnessId,
    sessions::{AgentModel, HostModelCatalog, RuntimeMode},
    settings::{FallbackModel, ModelDefaults, SettingChange},
};
use minicode_connection::model_catalogs::ModelCatalogs;
use minicode_ui::Button;
use minicode_ui::controls::{Select, SelectLook, SettingsGroup, SettingsRow};
use minicode_ui::popover::Side;
use std::collections::BTreeMap;

pub struct NewChats {
    pub(in crate::settings) reveal: crate::settings::search::Reveal,
    data: Entity<Data>,
    catalogs: Entity<ModelCatalogs>,
    catalog: Option<HostModelCatalog>,
    catalog_error: Option<String>,
    reading: bool,
    access: Entity<crate::access_picker::AccessPicker>,
    _access: Subscription,
    primary: Entity<ModelPicker>,
    chain: Entity<FallbackChain>,
    _pickers: Vec<Subscription>,
    _catalog: Subscription,
    _data: Subscription,
}

impl NewChats {
    pub fn new(data: Entity<Data>, cx: &mut Context<Self>) -> Self {
        let watched = cx.observe(&data, |page: &mut Self, _, cx| {
            page.sync_access(cx);
            page.sync_pickers(cx);
            cx.notify();
        });
        let access =
            cx.new(|cx| crate::access_picker::AccessPicker::new(RuntimeMode::Supervised, None, cx));
        let access_changed = cx.subscribe(
            &access,
            |page: &mut Self, _, picked: &crate::access_picker::AccessPicked, cx| {
                if !page.data.read(cx).disabled("models.defaults", cx)
                    && let Some(start) = page.choice(cx)
                {
                    page.fix(
                        start.choice.harness,
                        start.choice.model,
                        start.choice.model_settings,
                        picked.0,
                        cx,
                    );
                }
            },
        );
        let catalogs = ModelCatalogs::shared(cx);
        let catalog_watch = cx.observe(&catalogs, |page: &mut Self, _, cx| {
            page.sync_catalog(cx);
        });
        let machine = data.read(cx).machine.clone();
        let primary = Self::picker(&machine, "new-chat", cx);
        let primary_events = cx.subscribe(&primary, |page, _, event: &ModelPickerEvent, cx| {
            page.picked(event, cx)
        });
        let chain = cx.new(|_| FallbackChain::new(machine.clone(), "fallback"));
        let chain_events = cx.subscribe(&chain, |page, _, changed: &FallbackChanged, cx| {
            page.set(SettingChange::ModelsFallbacks(changed.0.clone()), cx)
        });
        let mut page = Self {
            reveal: Default::default(),
            data,
            catalogs,
            catalog: None,
            catalog_error: None,
            reading: false,
            access,
            _access: access_changed,
            primary,
            chain,
            _pickers: vec![primary_events, chain_events],
            _catalog: catalog_watch,
            _data: watched,
        };
        let machine = page.data.read(cx).machine.clone();
        page.catalogs.update(cx, |catalogs, cx| {
            catalogs.ensure(&machine.machines, &machine.id, cx);
        });
        page.sync_catalog(cx);
        page.sync_pickers(cx);
        page
    }

    fn picker(
        machine: &crate::machine::Machine,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Entity<ModelPicker> {
        let (machine, name) = (machine.clone(), name.to_owned());
        cx.new(|cx| {
            let mut picker =
                ModelPicker::new(machine, None, HarnessId::new("claude"), String::new(), cx);
            picker.name_card(name, Side::Bottom);
            picker
        })
    }

    fn sync_pickers(&mut self, cx: &mut Context<Self>) {
        let data = self.data.read(cx);
        let list = data.values().daemon.models_fallbacks;
        let (primary_off, backup_off) = (
            data.disabled("models.defaults", cx) || self.reading,
            data.disabled("models.fallbacks", cx) || self.reading,
        );
        if let Some(start) = self.choice(cx) {
            let choice = start.choice;
            self.primary.update(cx, |picker, cx| {
                picker.set_choice(choice.harness, choice.model, choice.model_settings, cx);
                picker.set_enabled(!primary_off, cx);
            });
        }
        let offered = self.offered();
        self.chain
            .update(cx, |chain, cx| chain.sync(list, offered, backup_off, cx));
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let machine = self.data.read(cx).machine.clone();
        self.catalogs.update(cx, |catalogs, cx| {
            catalogs.load(&machine.machines, &machine.id, None, &HARNESSES, true, cx);
        });
        self.sync_catalog(cx);
    }

    fn sync_catalog(&mut self, cx: &mut Context<Self>) {
        let machine = &self.data.read(cx).machine.id;
        let catalogs = self.catalogs.read(cx);
        if let Some(state) = catalogs.state(machine, None) {
            self.reading = !state.settled(&HARNESSES);
            self.catalog = (HARNESSES
                .iter()
                .any(|harness| state.phase(harness) == models::CatalogPhase::Ready)
                || !state.catalog.models.is_empty())
            .then(|| state.catalog.clone());
            let errors: Vec<_> = HARNESSES
                .iter()
                .filter_map(|harness| state.error(harness))
                .collect();
            self.catalog_error = (!errors.is_empty()).then(|| errors.join("\n"));
        }
        self.sync_access(cx);
        self.sync_pickers(cx);
        cx.notify();
    }

    fn sync_access(&mut self, cx: &mut Context<Self>) {
        if let Some(start) = self.choice(cx) {
            self.access
                .update(cx, |access, cx| access.set(start.access, false, cx));
        }
    }

    fn set(&self, change: SettingChange, cx: &mut Context<Self>) {
        self.data.update(cx, |data, cx| data.set(change, cx));
    }

    fn fix(
        &self,
        harness: HarnessId,
        model: String,
        settings: BTreeMap<String, String>,
        mode: RuntimeMode,
        cx: &mut Context<Self>,
    ) {
        self.set(
            SettingChange::ModelsDefaults(ModelDefaults {
                default_harness: Some(harness),
                default_models: BTreeMap::from([(harness, model)]),
                default_model_settings: BTreeMap::from([(harness, settings)]),
                runtime_mode: Some(mode),
            }),
            cx,
        );
    }

    fn offered(&self) -> Vec<AgentModel> {
        self.catalog
            .as_ref()
            .map(|catalog| {
                minicode_app_client::rules::new_chat::HARNESS_ORDER
                    .iter()
                    .flat_map(|harness| catalog.models.get(harness).into_iter().flatten().cloned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn choice(&self, cx: &gpui::App) -> Option<crate::new_session::Start> {
        let settings = self.data.read(cx).values().daemon;
        self.catalog.as_ref().and_then(|catalog| {
            crate::new_session::start_from(
                &settings.models_defaults,
                &settings.models_last_used,
                &settings.models_picker_hidden,
                catalog,
            )
        })
    }

    fn picked(&mut self, event: &ModelPickerEvent, cx: &mut Context<Self>) {
        let Some(start) = self.choice(cx) else {
            return;
        };
        let current = FallbackModel {
            harness: start.choice.harness,
            model: start.choice.model,
            model_settings: start.choice.model_settings,
        };
        let next = match event {
            ModelPickerEvent::Model { harness, model } => FallbackModel {
                harness: *harness,
                model: model.clone(),
                model_settings: self
                    .offered()
                    .into_iter()
                    .find(|offered| offered.harness == *harness && offered.id == *model)
                    .map(|offered| {
                        models::project_model_settings(&offered.settings, &current.model_settings)
                    })
                    .unwrap_or_default(),
            },
            ModelPickerEvent::Settings(values) => FallbackModel {
                model_settings: values.clone(),
                ..current
            },
        };
        self.fix(
            next.harness,
            next.model,
            next.model_settings,
            start.access,
            cx,
        );
    }
}

impl Render for NewChats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let data = self.data.read(cx);
        let settings = data.values().daemon;
        let loaded = data.loaded;
        let machine = data.machine.clone();
        let disabled =
            data.disabled("models.defaults", cx) || self.reading || self.catalog.is_none();
        let backup_disabled = data.disabled("models.fallbacks", cx) || self.reading;
        let idle_disabled = data.disabled("sessions.idleCompaction", cx);
        let archive_disabled = data.disabled("sessions.autoArchiveDays.minicode", cx);
        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(32.))
            .children(super::state_text(&machine, loaded, cx).map(|state| div().child(state)))
            .children(
                self.catalog_error
                    .clone()
                    .map(|error| super::error(error, cx)),
            );
        let mut group = SettingsGroup::new(super::look(cx)).title("New chats");
        if !loaded {
            return page.child(group).child(if super::online(&machine, cx) {
                "Loading settings…"
            } else {
                ""
            });
        }
        if self.catalog.is_none() {
            page = page
                .child(if self.reading {
                    "Loading models…"
                } else {
                    "Could not read models"
                })
                .child(
                    Button::secondary("retry-models", "Retry")
                        .disabled(self.reading || !super::online(&machine, cx))
                        .on_click(cx.listener(|page, _, _, cx| page.load(cx))),
                );
        }
        if self.catalog_error.is_some() && self.catalog.is_some() {
            page = page.child(
                Button::secondary("retry-cached-models", "Retry")
                    .disabled(self.reading || !super::online(&machine, cx))
                    .on_click(cx.listener(|page, _, _, cx| page.load(cx))),
            );
        }
        let reuse =
            minicode_app_client::rules::new_chat::reuses_last_used(&settings.models_defaults);
        let choice = self.choice(cx);
        group = group.row(super::toggle(
            &self.reveal,
            "reuse-last-used",
            "Reuse last used",
            reuse,
            disabled || (reuse && choice.is_none()),
            cx,
            |page, on, cx| {
                if on {
                    page.set(SettingChange::ModelsDefaults(ModelDefaults::default()), cx);
                } else if let Some(start) = page.choice(cx) {
                    page.fix(
                        start.choice.harness,
                        start.choice.model,
                        start.choice.model_settings,
                        start.access,
                        cx,
                    );
                }
            },
        ));
        if !reuse {
            let theme = *minicode_ui::theme(cx);
            let (button, card) = self.primary.update(cx, |picker, cx| {
                (
                    picker.render_model_button(&theme, window, cx),
                    picker.render_model_card(&theme, window, cx),
                )
            });
            let mut controls = div()
                .flex()
                .items_center()
                .gap_2()
                .children(button)
                .child(self.primary.clone())
                .children(card);
            if let Some(start) = choice.clone() {
                controls = if disabled {
                    controls.child(
                        Button::secondary(
                            "new-chat-access",
                            minicode_app_client::rules::labels::runtime_mode_label(start.access),
                        )
                        .icon(crate::access_picker::mode_icon(start.access))
                        .disabled(true),
                    )
                } else {
                    controls.child(self.access.clone())
                };
            }
            group = group.row(self.reveal.row(
                "new-chat-model",
                SettingsRow::new("Model"),
                controls,
                cx,
            ));
        }
        let backups = settings.models_fallbacks;
        let primary = choice.map(|start| FallbackModel {
            harness: start.choice.harness,
            model: start.choice.model,
            model_settings: start.choice.model_settings,
        });
        let candidates: Vec<_> = self
            .offered()
            .into_iter()
            .map(|model| FallbackModel {
                harness: model.harness,
                model: model.id,
                model_settings: BTreeMap::new(),
            })
            .collect();
        let page_entity = cx.weak_entity();
        let add = crate::fallback_chain::add_fallback_control(
            "add-fallback",
            &backups,
            &candidates,
            primary.as_ref(),
            backup_disabled,
            move |list, _, cx| {
                let _ = page_entity.update(cx, |page, cx| {
                    page.set(SettingChange::ModelsFallbacks(list), cx)
                });
            },
        );
        let mut fallback = SettingsGroup::new(super::look(cx))
            .title("Fallback models")
            .action(add);
        fallback = if backups.is_empty() {
            fallback.empty("No fallback models")
        } else {
            fallback.child(self.chain.clone())
        };
        let days = settings.sessions_auto_archive_days_minicode;
        let weak = cx.weak_entity();
        let sessions = SettingsGroup::new(super::look(cx))
            .title("Sessions")
            .row(
                super::toggle(
                    &self.reveal,
                    "idle-compaction",
                    "Idle compaction",
                    settings.sessions_idle_compaction,
                    idle_disabled,
                    cx,
                    |page, on, cx| page.set(SettingChange::SessionsIdleCompaction(on), cx),
                )
                .description(
                    "Compact sessions on this machine after 50 minutes of inactivity, when safe.",
                ),
            )
            .row(
                self.reveal.row(
                    "auto-archive",
                    SettingsRow::new("Auto-archive after"),
                    Select::new(
                        "auto-archive",
                        "Auto-archive after",
                        auto_archive_choices(days)
                            .into_iter()
                            .map(|days| (days, auto_archive_label(days).into()))
                            .collect(),
                        days,
                        SelectLook::minicode(minicode_ui::theme(cx)),
                    )
                    .disabled(archive_disabled)
                    .on_change(move |days, _, cx| {
                        let _ = weak.update(cx, |page, cx| {
                            page.set(SettingChange::SessionsAutoArchiveDaysMinicode(*days), cx)
                        });
                    }),
                    cx,
                ),
            );
        page = page
            .child(group)
            .child(self.reveal.control("fallback-models", fallback, cx))
            .child(sessions);
        page
    }
}
