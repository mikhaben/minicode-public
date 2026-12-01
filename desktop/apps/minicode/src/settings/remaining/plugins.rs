use crate::machine::Machine;
use gpui::{Context, Hsla, SharedString, Subscription, Task, Window, div, prelude::*, px};
use minicode_connection::minicode_protocol::backend::NoParams;
use minicode_connection::minicode_protocol::plugins::{
    EnabledPlugin, PluginInfo, PluginsList, PluginsListResult,
};
use minicode_connection::minicode_protocol::settings::{
    SettingChange, SettingKey, SettingsGet, SettingsGetParams, SettingsSet, SettingsSetParams,
    SettingsSetResult,
};
use minicode_theme::Theme;
use minicode_ui::controls::{SettingsGroup, SettingsRow, Toggle, ToggleLook};
use minicode_ui::type_scale::{PX_12, TypeScaled};

pub const CHANGED: &str = "Changed since it was turned on";
pub const TRUST_NOTE: &str = "plugins-trust-note";
pub const TRUNCATED: &str = "plugins-truncated";
const TRUST: &str =
    "Plugin commands run as this machine's user, and the scripts they call run as edited.";
const MORE: &str = "This folder holds more plugins than the list shows.";
const LINE_GAP: f32 = 4.;

type Written = Result<SettingsSetResult, minicode_connection::link::CommandError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginState {
    Problem(String),
    Changed,
    Failed(String),
}

impl PluginState {
    fn text(&self) -> &str {
        match self {
            PluginState::Problem(text) | PluginState::Failed(text) => text,
            PluginState::Changed => CHANGED,
        }
    }

    fn ink(&self, theme: &Theme) -> Hsla {
        match self {
            PluginState::Changed => theme.needs,
            PluginState::Problem(_) | PluginState::Failed(_) => theme.failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRow {
    pub id: String,
    pub title: String,
    pub version: Option<String>,
    pub digest: String,
    pub commands: Vec<String>,
    pub enabled: bool,
    pub can_enable: bool,
    pub state: Option<PluginState>,
}

pub fn plugin_row(info: &PluginInfo) -> PluginRow {
    let state = if let Some(problem) = &info.problem {
        Some(PluginState::Problem(problem.clone()))
    } else if info.changed {
        Some(PluginState::Changed)
    } else {
        info.last_error
            .as_ref()
            .map(|error| PluginState::Failed(error.message.clone()))
    };
    PluginRow {
        id: info.id.clone(),
        title: info.name.clone().unwrap_or_else(|| info.id.clone()),
        version: info.version.clone(),
        digest: info.digest.clone(),
        commands: info
            .badges
            .iter()
            .map(|badge| badge.command.join(" "))
            .collect(),
        enabled: info.enabled,
        can_enable: info.problem.is_none(),
        state,
    }
}

pub fn enabled_after(
    mut entries: Vec<EnabledPlugin>,
    id: &str,
    digest: &str,
    on: bool,
) -> Vec<EnabledPlugin> {
    entries.retain(|entry| entry.id != id);
    if on {
        entries.push(EnabledPlugin {
            id: id.to_owned(),
            digest: digest.to_owned(),
        });
    }
    entries.sort();
    entries
}

pub fn empty_line(list: &PluginsListResult) -> Option<String> {
    list.plugins
        .is_empty()
        .then(|| format!("No plugins in {}", list.folder))
}

pub struct Plugins {
    machine: Machine,
    list: Option<PluginsListResult>,
    error: Option<String>,
    saving: bool,
    wanted: std::collections::BTreeMap<String, (String, bool)>,
    inflight: std::collections::BTreeMap<String, (String, bool)>,
    written: std::collections::BTreeMap<String, bool>,
    online: bool,
    generation: u64,
    _load: Option<Task<()>>,
    _save: Option<Task<()>>,
    _status: Subscription,
}

impl Plugins {
    pub fn new(machine: Machine, cx: &mut Context<Self>) -> Self {
        let online = super::online(&machine, cx);
        let status = cx.observe(&machine.machines, |page: &mut Self, _, cx| {
            let online = super::online(&page.machine, cx);
            let reconnect = online && !page.online;
            page.online = online;
            if reconnect {
                page.load(cx);
            }
            cx.notify();
        });
        let mut page = Self {
            machine,
            list: None,
            error: None,
            saving: false,
            wanted: Default::default(),
            inflight: Default::default(),
            written: Default::default(),
            online,
            generation: 0,
            _load: None,
            _save: None,
            _status: status,
        };
        page.load(cx);
        page
    }

    pub fn rows(&self) -> Vec<PluginRow> {
        self.list
            .as_ref()
            .map(|list| list.plugins.iter().map(plugin_row).collect())
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::settings) fn listed(&self) -> Option<&PluginsListResult> {
        self.list.as_ref()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let request = self.machine.request::<PluginsList>(NoParams {}, cx);
        self._load = Some(cx.spawn(async move |page, cx| {
            let result = request.await;
            let _ = page.update(cx, |page, cx| {
                if page.generation != generation {
                    return;
                }
                match result {
                    Ok(list) => {
                        page.list = Some(list);
                        page.written.clear();
                        page.error = None;
                    }
                    Err(error) => page.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
    }

    fn set_enabled(&mut self, id: String, digest: String, on: bool, cx: &mut Context<Self>) {
        if !super::online(&self.machine, cx) {
            return;
        }
        self.wanted.insert(id, (digest, on));
        if !self.saving {
            self.save(cx);
        }
        cx.notify();
    }

    fn shown(&self, id: &str, listed: bool) -> bool {
        self.wanted
            .get(id)
            .or_else(|| self.inflight.get(id))
            .map(|(_, on)| *on)
            .or_else(|| self.written.get(id).copied())
            .unwrap_or(listed)
    }

    fn pending(&self, id: &str) -> bool {
        self.wanted.contains_key(id) || self.inflight.contains_key(id)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.inflight = std::mem::take(&mut self.wanted);
        if self.inflight.is_empty() {
            return;
        }
        self.saving = true;
        self.error = None;
        let batch = self.inflight.clone();
        let read = self.machine.request::<SettingsGet>(
            SettingsGetParams {
                keys: vec![SettingKey::PluginsEnabled],
            },
            cx,
        );
        self._save = Some(cx.spawn(async move |page, cx| {
            let entries = match read.await {
                Ok(current) => current
                    .values
                    .into_iter()
                    .find_map(|change| match change {
                        SettingChange::PluginsEnabled(entries) => Some(entries),
                        _ => None,
                    })
                    .ok_or_else(|| "The machine did not return plugins.enabled".to_owned()),
                Err(error) => Err(error.to_string()),
            };
            let written = match entries {
                Ok(entries) => {
                    let next = batch.iter().fold(entries, |entries, (id, (digest, on))| {
                        enabled_after(entries, id, digest, *on)
                    });
                    let write = page.update(cx, |page, cx| page.write(next, cx));
                    let Ok(write) = write else {
                        return;
                    };
                    write.await.map(drop).map_err(|error| error.to_string())
                }
                Err(error) => Err(error),
            };
            let _ = page.update(cx, |page, cx| {
                page.saving = false;
                let batch = std::mem::take(&mut page.inflight);
                match written {
                    Ok(()) => {
                        page.written
                            .extend(batch.into_iter().map(|(id, (_, on))| (id, on)));
                        page.load(cx);
                    }
                    Err(error) => page.error = Some(error),
                }
                page.save(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn write(&self, entries: Vec<EnabledPlugin>, cx: &Context<Self>) -> Task<Written> {
        self.machine.request::<SettingsSet>(
            SettingsSetParams {
                key: SettingKey::PluginsEnabled,
                value: serde_json::to_value(entries).expect("enabled plugins serialize"),
            },
            cx,
        )
    }

    fn row(
        &self,
        row: PluginRow,
        writable: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> SettingsRow {
        let mono = minicode_ui::font::mono_family(cx);
        let weak = cx.weak_entity();
        let (id, digest) = (row.id.clone(), row.digest.clone());
        let toggle = Toggle::new(
            SharedString::from(format!("plugin-toggle-{}", row.id)),
            row.title.clone(),
            self.shown(&row.id, row.enabled),
            ToggleLook::minicode(theme),
        )
        .disabled(!writable || !row.can_enable)
        .pending(self.pending(&row.id))
        .on_change(crate::settings::with_switch_sound(move |on, _, cx| {
            let _ = weak.update(cx, |page, cx| {
                page.set_enabled(id.clone(), digest.clone(), on, cx);
            });
        }));
        let selector = format!("plugin-{}", row.id);
        let below = div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .flex()
            .flex_col()
            .gap(px(LINE_GAP))
            .text_step(PX_12)
            .children(row.commands.iter().map(|command| {
                div()
                    .font_family(mono.clone())
                    .text_color(theme.text_secondary)
                    .child(command.clone())
            }))
            .children(row.state.as_ref().map(|state| {
                div()
                    .text_color(state.ink(theme))
                    .child(state.text().to_owned())
            }));
        let line = SettingsRow::new(row.title).control(toggle).below(below);
        match row.version {
            Some(version) => line.description(version),
            None => line,
        }
    }
}

impl Render for Plugins {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *minicode_ui::theme(cx);
        let writable = super::online(&self.machine, cx);
        let note = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .text_step(PX_12)
                .text_color(theme.text_tertiary)
                .child(text)
        };
        let mut page = div()
            .flex()
            .flex_col()
            .gap_6()
            .children(
                super::state_text(&self.machine, self.list.is_some(), cx)
                    .map(|state| div().child(state)),
            )
            .children(self.error.clone().map(|error| super::error(error, cx)));
        let Some(list) = &self.list else {
            return page;
        };
        let mut group = SettingsGroup::new(super::look(cx));
        if let Some(empty) = empty_line(list) {
            group = group.empty(empty);
        }
        for row in self.rows() {
            group = group.row(self.row(row, writable, &theme, cx));
        }
        page = page.child(group);
        if list.truncated {
            page = page.child(note(TRUNCATED, MORE));
        }
        if !list.plugins.is_empty() {
            page = page.child(note(TRUST_NOTE, TRUST));
        }
        page
    }
}
