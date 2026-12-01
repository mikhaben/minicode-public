use std::collections::BTreeMap;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Role, StatefulInteractiveElement, Styled, Subscription, div, prelude::FluentBuilder, px,
};
use minicode_app_client::rules::labels::harness_title;
use minicode_app_client::rules::models::{
    CatalogPhase, ModelPick, last_model_pick, preferred_model_settings,
};
use minicode_app_client::rules::new_chat::NewChatChoice;
use minicode_app_client::rules::requests::running_turn_harness;
use minicode_connection::minicode_protocol::HarnessId;
use minicode_connection::minicode_protocol::sessions::{
    HostSession, RuntimeMode, SessionConfigureParams, SessionStatus, SessionsConfigure,
};
use minicode_connection::minicode_protocol::settings::{
    FavoriteModel, LastUsedModel, SettingChange, SettingKey, SettingsGet, SettingsGetParams,
    SettingsSet, SettingsSetParams,
};
use minicode_connection::model_catalogs::ModelCatalogs;
use minicode_theme::Theme;

use super::{Composer, ComposerEvent};
use crate::access_picker::{AccessPicked, AccessPicker};
use crate::model_picker::{ModelPicker, ModelPickerEvent, resolve_model};
use crate::source_control::problem;
use minicode_ui::type_scale::{PX_12, TextStep, TypeScaled};

pub const LOADING_MODELS: &str = "Loading models…";
pub const RETRY: &str = "Retry";

pub fn models_unavailable(harness: &HarnessId) -> String {
    format!(
        "{} models unavailable",
        harness_title(harness).unwrap_or(harness.as_str())
    )
}

const STATUS_GAP: f32 = 8.;
const STATUS_PAD_X: f32 = 8.;
const STATUS_TEXT: TextStep = PX_12;
const HARNESS_SWITCH_GAP: f32 = 8.;
const HARNESS_SWITCH_TEXT: TextStep = PX_12;

struct Followed {
    project_id: Option<String>,
    session_id: Option<String>,
    harness: HarnessId,
    model: String,
    values: BTreeMap<String, String>,
    runtime_mode: RuntimeMode,
    busy: bool,
}

pub(super) struct ModelBar {
    picker: Entity<ModelPicker>,
    access: Entity<AccessPicker>,
    _access: Subscription,
    project_id: Option<String>,
    session_id: Option<String>,
    harness: HarnessId,
    model: String,
    values: BTreeMap<String, String>,
    runtime_mode: RuntimeMode,
    phase: Option<CatalogPhase>,
    harness_switch: Option<String>,
    _events: Subscription,
    _catalog: Subscription,
}

pub(super) type FollowedModel = (
    Option<String>,
    Option<String>,
    HarnessId,
    String,
    BTreeMap<String, String>,
    RuntimeMode,
);

impl Composer {
    pub(super) fn followed_model(&self) -> Option<FollowedModel> {
        self.model_bar.as_ref().map(|bar| {
            (
                bar.project_id.clone(),
                bar.session_id.clone(),
                bar.harness,
                bar.model.clone(),
                bar.values.clone(),
                bar.runtime_mode,
            )
        })
    }

    pub(super) fn follow_model(&mut self, host: &HostSession, cx: &mut Context<Self>) {
        let session = &host.session;
        self.follow_bar(
            Followed {
                project_id: Some(host.project_id.clone()),
                session_id: Some(session.id.clone()),
                harness: session.harness,
                model: session.model.clone(),
                values: session.model_settings.clone(),
                runtime_mode: session.runtime_mode,
                busy: host.status == SessionStatus::Running,
            },
            cx,
        );
        let switch = running_turn_harness(host)
            .filter(|running| **running != session.harness)
            .map(|_| harness_switch_label(&session.harness));
        if let Some(bar) = &mut self.model_bar
            && bar.harness_switch != switch
        {
            bar.harness_switch = switch;
            cx.notify();
        }
    }

    pub fn follow_start(
        &mut self,
        project_id: Option<String>,
        choice: &NewChatChoice,
        access: RuntimeMode,
        cx: &mut Context<Self>,
    ) {
        self.follow_bar(
            Followed {
                project_id,
                session_id: None,
                harness: choice.harness,
                model: choice.model.clone(),
                values: choice.model_settings.clone(),
                runtime_mode: access,
                busy: false,
            },
            cx,
        );
    }

    fn follow_bar(&mut self, followed: Followed, cx: &mut Context<Self>) {
        let Followed {
            project_id,
            session_id,
            harness,
            model,
            values,
            runtime_mode,
            busy,
        } = followed;
        self.follow_command_harness(&harness, cx);
        if self
            .model_bar
            .as_ref()
            .is_some_and(|bar| bar.project_id != project_id)
        {
            self.model_bar = None;
        }
        let bar = match &mut self.model_bar {
            Some(bar) => bar,
            None => {
                let (machine, project) = (self.machine.clone(), project_id.clone());
                let picker = cx.new(|cx| {
                    let mut picker = ModelPicker::new(machine, project, harness, model.clone(), cx);
                    picker.name_card("composer", minicode_ui::popover::Side::Top);
                    picker
                });
                let events = cx.subscribe(&picker, |composer, _, event, cx| {
                    composer.model_event(event, cx)
                });
                let catalogs = ModelCatalogs::shared(cx);
                let catalog = cx.observe(&catalogs, |composer, _, cx| {
                    let phase = composer.models_phase(cx);
                    if let Some(bar) = composer.model_bar.as_mut()
                        && bar.phase != phase
                    {
                        bar.phase = phase;
                        cx.emit(ComposerEvent::ModelsPhaseChanged);
                        cx.notify();
                    }
                });
                let prompt = gpui::Focusable::focus_handle(&self.field, cx);
                let access = cx.new(|cx| {
                    let mut access = AccessPicker::new(runtime_mode, Some(prompt), cx);
                    access.set_plain(true);
                    access
                });
                let picked = cx.subscribe(&access, |composer, _, AccessPicked(mode), cx| {
                    composer.access_picked(*mode, cx)
                });
                self.model_bar.insert(ModelBar {
                    picker,
                    access,
                    _access: picked,
                    project_id: project_id.clone(),
                    session_id: session_id.clone(),
                    harness,
                    model: model.clone(),
                    values: values.clone(),
                    runtime_mode,
                    phase: None,
                    harness_switch: None,
                    _events: events,
                    _catalog: catalog,
                })
            }
        };
        bar.session_id = session_id;
        bar.harness = harness;
        bar.model = model.clone();
        bar.values = values.clone();
        bar.runtime_mode = runtime_mode;
        bar.access
            .update(cx, |access, cx| access.set(runtime_mode, busy, cx));
        let recents = self.model_recents.clone();
        bar.picker.update(cx, |picker, cx| {
            picker.set_choice(harness, model, values, cx);
            picker.set_recents(recents, cx);
        });
    }

    pub fn set_model_recents(&mut self, recents: Vec<FavoriteModel>, cx: &mut Context<Self>) {
        if let Some(input) = self.queued_input(cx) {
            input.update(cx, |input, cx| input.set_model_recents(recents.clone(), cx));
        }
        self.model_recents = recents.clone();
        if let Some(bar) = &self.model_bar {
            bar.picker
                .update(cx, |picker, cx| picker.set_recents(recents, cx));
        }
    }

    pub fn model_picker(&self) -> Option<&Entity<ModelPicker>> {
        self.model_bar.as_ref().map(|bar| &bar.picker)
    }

    pub(super) fn model_card_open(&self, cx: &gpui::App) -> bool {
        self.model_bar
            .as_ref()
            .is_some_and(|bar| bar.picker.read(cx).card_open())
    }

    pub(super) fn model_menu_open(&self, cx: &gpui::App) -> bool {
        self.model_bar
            .as_ref()
            .is_some_and(|bar| bar.picker.read(cx).is_open())
    }

    fn model_event(&mut self, event: &ModelPickerEvent, cx: &mut Context<Self>) {
        let Some(bar) = &self.model_bar else {
            return;
        };
        let picker = bar.picker.read(cx);
        let last_used = picker.last_used().cloned();
        match event {
            ModelPickerEvent::Model { harness, model } => {
                let state = picker.state(cx);
                let picked = resolve_model(state, *harness, model);
                let listed = state.is_some_and(|state| !state.models(harness).is_empty());
                let settings = preferred_model_settings(
                    &last_used.clone().unwrap_or_default(),
                    &picked,
                    &bar.values,
                    listed,
                );
                let same = bar.harness == *harness;
                let kept = bar.values.clone();
                if let Some(previous) = last_used {
                    self.save_last_used(
                        last_model_pick(
                            &previous,
                            ModelPick {
                                harness: *harness,
                                model: Some(&picked.id),
                                settings: same.then_some(&kept),
                                fill: same,
                            },
                        ),
                        cx,
                    );
                }
                self.configure(*harness, picked.id.clone(), settings, cx);
                cx.emit(ComposerEvent::ModelPicked(FavoriteModel {
                    harness: *harness,
                    model: picked.id,
                }));
            }
            ModelPickerEvent::Settings(values) => {
                let (harness, model) = (bar.harness, bar.model.clone());
                if let Some(previous) = last_used {
                    self.save_last_used(
                        last_model_pick(
                            &previous,
                            ModelPick {
                                harness,
                                model: Some(&model),
                                settings: Some(values),
                                fill: false,
                            },
                        ),
                        cx,
                    );
                }
                self.configure(harness, model, values.clone(), cx);
            }
        }
    }

    fn access_picked(&mut self, mode: RuntimeMode, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.model_bar else {
            return;
        };
        bar.runtime_mode = mode;
        let (harness, model, values) = (bar.harness, bar.model.clone(), bar.values.clone());
        self.configure(harness, model, values, cx);
        self.save_last_access(mode, cx);
    }

    fn save_last_access(&self, mode: RuntimeMode, cx: &mut Context<Self>) {
        save_last_access(&self.machine, mode, cx);
    }

    pub(super) fn access_menu_open(&self, cx: &gpui::App) -> bool {
        self.model_bar
            .as_ref()
            .is_some_and(|bar| bar.access.read(cx).is_open())
    }

    fn save_last_used(&self, last_used: LastUsedModel, cx: &mut Context<Self>) {
        let Ok(value) = serde_json::to_value(&last_used) else {
            return;
        };
        self.machine
            .request::<SettingsSet>(
                SettingsSetParams {
                    key: SettingKey::ModelsLastUsed,
                    value,
                },
                cx,
            )
            .detach();
    }

    fn configure(
        &mut self,
        harness: HarnessId,
        model: String,
        model_settings: BTreeMap<String, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(bar) = &self.model_bar else {
            return;
        };
        let Some(session_id) = bar.session_id.clone() else {
            let choice = NewChatChoice {
                harness,
                model,
                model_settings,
                fell_back: None,
            };
            cx.emit(ComposerEvent::DraftStart(choice, bar.runtime_mode));
            return;
        };
        let request = self.machine.request::<SessionsConfigure>(
            SessionConfigureParams {
                session_id,
                model,
                model_settings,
                runtime_mode: bar.runtime_mode,
                harness: Some(harness),
                app: None,
            },
            cx,
        );
        cx.spawn(async move |composer, cx| {
            if let Err(error) = request.await {
                let _ = composer.update(cx, |composer, cx| {
                    composer.file_notice = Some(problem(error));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn models_phase(&self, cx: &App) -> Option<CatalogPhase> {
        let bar = self.model_bar.as_ref()?;
        Some(
            ModelCatalogs::read_shared(cx)
                .and_then(|catalogs| {
                    catalogs
                        .state(&self.machine.id, bar.project_id.as_deref())
                        .map(|state| state.phase(&bar.harness))
                })
                .unwrap_or(CatalogPhase::Loading),
        )
    }

    pub fn models_pending(&self, cx: &App) -> bool {
        self.models_phase(cx)
            .is_some_and(|phase| phase != CatalogPhase::Ready)
    }

    pub fn retry_models(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &self.model_bar else {
            return;
        };
        let (machines, id, project, harness) = (
            self.machine.machines.clone(),
            self.machine.id.clone(),
            bar.project_id.clone(),
            bar.harness,
        );
        ModelCatalogs::shared(cx).update(cx, |catalogs, cx| {
            catalogs.load(&machines, &id, project, &[harness], true, cx)
        });
    }

    pub(super) fn render_model_controls(
        &self,
        compact: bool,
        theme: &Theme,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (Some(bar), Some(phase)) = (self.model_bar.as_ref(), self.models_phase(cx)) else {
            return Vec::new();
        };
        let switch = bar.harness_switch.clone().map(|label| {
            div()
                .id("composer-harness-switch")
                .debug_selector(|| "composer-harness-switch".to_owned())
                .ml(px(HARNESS_SWITCH_GAP))
                .flex_shrink(super::footer::SHRINKS_FIRST)
                .min_w_0()
                .truncate()
                .text_step(HARNESS_SWITCH_TEXT)
                .text_color(theme.text_tertiary)
                .child(label)
                .into_any_element()
        });
        let (picker, access) = (bar.picker.clone(), bar.access.clone());
        let access_control = if compact {
            access.update(cx, |access, cx| {
                access.render_footer(true, theme, cx).into_any_element()
            })
        } else {
            access.into_any_element()
        };
        if phase == CatalogPhase::Ready {
            let button = picker.update(cx, |picker, cx| {
                picker.render_footer_button(compact, theme, window, cx)
            });
            if compact {
                let card =
                    picker.update(cx, |picker, cx| picker.render_model_card(theme, window, cx));
                return vec![
                    div()
                        .flex()
                        .flex_none()
                        .children(button)
                        .child(picker)
                        .children(card)
                        .into_any_element(),
                    access_control,
                ];
            }
            return button
                .into_iter()
                .chain([picker.into_any_element(), access_control])
                .chain(switch)
                .collect();
        }
        let failed = phase == CatalogPhase::Failed;
        let text = if failed {
            models_unavailable(&bar.harness)
        } else {
            LOADING_MODELS.to_owned()
        };
        let link = theme.text;
        vec![
            div()
                .id("composer-models-status")
                .debug_selector(|| "composer-models-status".to_owned())
                .role(Role::Status)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(STATUS_GAP))
                .px(px(STATUS_PAD_X))
                .text_step(STATUS_TEXT)
                .text_color(theme.text_faint)
                .child(text)
                .when(failed, |status| {
                    status.child(
                        div()
                            .id("composer-models-retry")
                            .debug_selector(|| "composer-models-retry".to_owned())
                            .role(Role::Button)
                            .cursor_pointer()
                            .text_color(link)
                            .underline()
                            .on_click(cx.listener(|composer, _, _, cx| composer.retry_models(cx)))
                            .child(RETRY),
                    )
                })
                .into_any_element(),
            access_control,
        ]
        .into_iter()
        .chain(switch)
        .collect()
    }

    pub fn access_picker(&self) -> Option<&Entity<AccessPicker>> {
        self.model_bar.as_ref().map(|bar| &bar.access)
    }
}

pub(crate) fn save_last_access(machine: &crate::machine::Machine, mode: RuntimeMode, cx: &mut App) {
    let read = machine.request::<SettingsGet>(
        SettingsGetParams {
            keys: vec![SettingKey::ModelsLastUsed],
        },
        cx,
    );
    let machine = machine.clone();
    cx.spawn(async move |cx| {
        let Ok(read) = read.await else {
            return;
        };
        let previous = read
            .values
            .into_iter()
            .find_map(|value| match value {
                SettingChange::ModelsLastUsed(last) => Some(last),
                _ => None,
            })
            .unwrap_or_default();
        let next = LastUsedModel {
            runtime_mode: Some(mode),
            ..previous
        };
        let Ok(value) = serde_json::to_value(&next) else {
            return;
        };
        let write = cx.update(|cx| {
            machine.request::<SettingsSet>(
                SettingsSetParams {
                    key: SettingKey::ModelsLastUsed,
                    value,
                },
                cx,
            )
        });
        let _ = write.await;
    })
    .detach();
}

pub fn harness_switch_label(harness: &HarnessId) -> String {
    let title = harness_title(harness).unwrap_or(harness.as_str());
    format!("Switches to {title} after this turn")
}
