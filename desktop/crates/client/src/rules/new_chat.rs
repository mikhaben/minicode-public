use std::collections::BTreeMap;

use minicode_protocol::HarnessId;
use minicode_protocol::sessions::{AgentModel, RuntimeMode};
use minicode_protocol::settings::{LastUsedModel, ModelDefaults};

use super::models::offered_setting_value;

pub const HARNESS_ORDER: [HarnessId; 4] = [
    HarnessId::new("claude"),
    HarnessId::new("codex"),
    HarnessId::new("opencode"),
    HarnessId::new("pi"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FellBackReason {
    NotInstalled,
    Hidden,
    NoModels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewChatChoice {
    pub harness: HarnessId,
    pub model: String,
    pub model_settings: BTreeMap<String, String>,
    pub fell_back: Option<(HarnessId, FellBackReason)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HarnessModels<'a> {
    pub models: &'a [AgentModel],
    pub default_model_id: Option<&'a str>,
}

pub struct NewChatInputs<'a> {
    pub defaults: &'a ModelDefaults,
    pub last_used: &'a LastUsedModel,
    pub picker_hidden: &'a [HarnessId],
    pub installed: &'a [HarnessId],
    pub catalog: &'a dyn Fn(&HarnessId) -> HarnessModels<'a>,
}

pub fn resolve_new_chat(inputs: &NewChatInputs) -> Option<NewChatChoice> {
    let unusable = |harness: &HarnessId| {
        if !inputs.installed.contains(harness) {
            Some(FellBackReason::NotInstalled)
        } else if inputs.picker_hidden.contains(harness) {
            Some(FellBackReason::Hidden)
        } else if (inputs.catalog)(harness).models.is_empty() {
            Some(FellBackReason::NoModels)
        } else {
            None
        }
    };
    let wanted = [inputs.defaults.default_harness, inputs.last_used.harness]
        .into_iter()
        .flatten()
        .find(|harness| HARNESS_ORDER.contains(harness));
    let from = wanted
        .and_then(|wanted| HARNESS_ORDER.iter().position(|harness| *harness == wanted))
        .unwrap_or(0);
    let harness = (0..HARNESS_ORDER.len())
        .map(|step| HARNESS_ORDER[(from + step) % HARNESS_ORDER.len()])
        .find(|candidate| unusable(candidate).is_none())?;
    let HarnessModels {
        models,
        default_model_id,
    } = (inputs.catalog)(&harness);
    let offered = |id: Option<&str>| {
        id.filter(|id| !id.is_empty())
            .and_then(|id| models.iter().find(|model| model.id == id))
    };
    let last_model = (inputs.last_used.harness == Some(harness))
        .then_some(inputs.last_used.model.as_deref())
        .flatten();
    let model = offered(
        inputs
            .defaults
            .default_models
            .get(&harness)
            .map(String::as_str),
    )
    .or_else(|| offered(last_model))
    .or_else(|| offered(default_model_id))
    .unwrap_or(&models[0]);
    let sources = [
        inputs.defaults.default_model_settings.get(&harness),
        inputs.last_used.settings_by_harness.get(&harness),
    ];
    let model_settings = model
        .settings
        .iter()
        .map(|setting| {
            let value = sources
                .iter()
                .flatten()
                .filter_map(|source| source.get(&setting.id))
                .find(|value| offered_setting_value(setting, Some(value)))
                .unwrap_or(&setting.value);
            (setting.id.clone(), value.clone())
        })
        .collect();
    Some(NewChatChoice {
        harness,
        model: model.id.clone(),
        model_settings,
        fell_back: wanted
            .filter(|wanted| *wanted != harness)
            .and_then(|wanted| unusable(&wanted).map(|reason| (wanted, reason))),
    })
}

pub fn new_chat_access(defaults: &ModelDefaults, last_used: &LastUsedModel) -> RuntimeMode {
    [defaults.runtime_mode, last_used.runtime_mode]
        .into_iter()
        .flatten()
        .find(|mode| *mode != RuntimeMode::Unknown)
        .unwrap_or(RuntimeMode::Supervised)
}

pub fn reuses_last_used(defaults: &ModelDefaults) -> bool {
    defaults.default_harness.is_none()
        && defaults.runtime_mode.is_none()
        && defaults.default_models.is_empty()
        && defaults.default_model_settings.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_chat_reuse_requires_every_default_source_to_be_empty() {
        let vectors: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../packages/core/src/newChat.reuse-vectors.json"
        )))
        .expect("shared new-chat reuse cases");
        for case in vectors {
            let defaults = serde_json::from_value(case["defaults"].clone()).expect("defaults");
            assert_eq!(
                reuses_last_used(&defaults),
                case["reuse"].as_bool().expect("reuse"),
                "{case}"
            );
        }
    }
}
