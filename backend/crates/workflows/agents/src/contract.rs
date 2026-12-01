use minicode_kernel::LogCause;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use minicode_protocol::AppId;
use minicode_protocol::agent::AgentErrorCode;
use minicode_sessions::agents::AgentMode;

const ACTIONS_JSON: &str = include_str!("actions.json");

#[derive(Debug, Deserialize)]
struct Descriptor {
    actions: BTreeMap<String, ActionSpec>,
}

#[derive(Debug, Deserialize)]
struct ActionSpec {
    modes: Vec<String>,
    #[serde(default)]
    app: Option<String>,
    effectful: bool,
    fields: BTreeMap<String, FieldSpec>,
    #[serde(default)]
    variants: Vec<VariantSpec>,
    example: String,
}

#[derive(Debug, Deserialize)]
struct FieldSpec {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    modes: Option<Vec<String>>,
    #[serde(default, rename = "enum")]
    allowed: Option<Vec<Value>>,
    #[serde(default)]
    format: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VariantSpec {
    when: Map<String, Value>,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    forbidden: Vec<String>,
    #[serde(default, rename = "oneOf")]
    one_of: Option<Vec<Vec<String>>>,
    #[serde(default)]
    requires: BTreeMap<String, Vec<String>>,
}

static CONTRACT: LazyLock<Descriptor> = LazyLock::new(|| {
    serde_json::from_str(ACTIONS_JSON).unwrap_or_else(|error| {
        tracing::error!(
            error_kind = %error.cause(),
            event = "agent.contract",
            subsystem = "agents",
            outcome = "error",
            "actions.json does not decode, so no agent action is allowed: {error}"
        );
        Descriptor {
            actions: BTreeMap::new(),
        }
    })
});

static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(ACTIONS_JSON).unwrap_or(Value::Null));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AgentAction {
    Help,
    Whoami,
    ModelsList,
    ProjectsList,
    SessionsList,
    SessionsGet,
    SessionsRead,
    SessionsStart,
    SessionsSend,
    SessionsStop,
    SessionsArchive,
    SessionsUnarchive,
    SessionsWatch,
    SessionsUnwatch,
    SessionsFocus,
    SessionsClose,
    SessionsRename,
    SessionsDraft,
    WorktreesList,
    WorktreesCreate,
    WorktreesRemove,
    FoldersList,
    FoldersMove,
    NotesList,
    NotesRead,
    NotesWrite,
    ArtifactsWrite,
    ArtifactsList,
    ArtifactsRead,
    AutomationsList,
    AutomationsGet,
    AutomationsSave,
    AutomationsDelete,
    AutomationsRun,
    AutomationsRuns,
    BadgeSet,
    BadgeClear,
    VisualsShow,
}

impl AgentAction {
    fn named(name: &str) -> Option<AgentAction> {
        Some(match name {
            "help" => AgentAction::Help,
            "whoami" => AgentAction::Whoami,
            "models.list" => AgentAction::ModelsList,
            "projects.list" => AgentAction::ProjectsList,
            "sessions.list" => AgentAction::SessionsList,
            "sessions.get" => AgentAction::SessionsGet,
            "sessions.read" => AgentAction::SessionsRead,
            "sessions.start" => AgentAction::SessionsStart,
            "sessions.send" => AgentAction::SessionsSend,
            "sessions.stop" => AgentAction::SessionsStop,
            "sessions.archive" => AgentAction::SessionsArchive,
            "sessions.unarchive" => AgentAction::SessionsUnarchive,
            "sessions.watch" => AgentAction::SessionsWatch,
            "sessions.unwatch" => AgentAction::SessionsUnwatch,
            "sessions.focus" => AgentAction::SessionsFocus,
            "sessions.close" => AgentAction::SessionsClose,
            "sessions.rename" => AgentAction::SessionsRename,
            "sessions.draft" => AgentAction::SessionsDraft,
            "worktrees.list" => AgentAction::WorktreesList,
            "worktrees.create" => AgentAction::WorktreesCreate,
            "worktrees.remove" => AgentAction::WorktreesRemove,
            "folders.list" => AgentAction::FoldersList,
            "folders.move" => AgentAction::FoldersMove,
            "notes.list" => AgentAction::NotesList,
            "notes.read" => AgentAction::NotesRead,
            "notes.write" => AgentAction::NotesWrite,
            "artifacts.write" => AgentAction::ArtifactsWrite,
            "artifacts.list" => AgentAction::ArtifactsList,
            "artifacts.read" => AgentAction::ArtifactsRead,
            "automations.list" => AgentAction::AutomationsList,
            "automations.get" => AgentAction::AutomationsGet,
            "automations.save" => AgentAction::AutomationsSave,
            "automations.delete" => AgentAction::AutomationsDelete,
            "automations.run" => AgentAction::AutomationsRun,
            "automations.runs" => AgentAction::AutomationsRuns,
            "badge.set" => AgentAction::BadgeSet,
            "badge.clear" => AgentAction::BadgeClear,
            "visuals.show" => AgentAction::VisualsShow,
            _ => return None,
        })
    }
}

pub(crate) fn action_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(".")
}

pub(crate) fn spoken(action: &str) -> String {
    action.replace('.', " ")
}

fn missing_permission(allowed: &[String]) -> (&'static str, &'static str) {
    if allowed.iter().any(|mode| mode == "orchestrate") {
        (
            "start-agents",
            "it needs permission to start agents, which the session that started this one \
             didn't give, or the user turned off for it",
        )
    } else {
        (
            "operator",
            "it needs Operator access over the whole app, which only the user turns on for a \
             session in Minicode",
        )
    }
}

fn other_app(command: &str, only: &str, app: AppId) -> AgentFailure {
    AgentFailure::new(
        AgentErrorCode::Forbidden,
        format!(
            "{command} serves only {only} sessions; this session belongs to app {app}. Run \
             minicode-cli help for what it can do."
        ),
    )
    .with_data(json!({ "reason": format!("{only}_app_only") }))
}

fn other_app_only(action: &str, app: AppId) -> Option<&'static str> {
    CONTRACT
        .actions
        .get(action)
        .and_then(|spec| spec.app.as_deref())
        .filter(|only| *only != app.as_str())
}

fn not_permitted(what: String, allowed: &[String]) -> AgentFailure {
    let (permission, why) = missing_permission(allowed);
    AgentFailure::new(
        AgentErrorCode::Forbidden,
        format!("{what} isn't available to this session: {why}. Run minicode-cli help for what it can do."),
    )
    .with_data(json!({ "permission": permission }))
}

pub(crate) fn coerce(action: &str, input: &mut Map<String, Value>) {
    let Some(spec) = CONTRACT.actions.get(action) else {
        return;
    };
    for (key, value) in input.iter_mut() {
        let (Some(field), Value::String(text)) = (spec.fields.get(key), &*value) else {
            continue;
        };
        let parsed = match field.kind.as_str() {
            "integer" | "number" | "boolean" | "object" | "stringArray" | "objectArray" => {
                serde_json::from_str::<Value>(text.trim()).ok()
            }
            _ => None,
        };
        if let Some(parsed) = parsed.filter(|parsed| !parsed.is_string()) {
            *value = parsed;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AgentFailure {
    pub code: AgentErrorCode,
    pub message: String,
    pub data: Option<Value>,
}

impl AgentFailure {
    pub(crate) fn new(code: AgentErrorCode, message: impl Into<String>) -> AgentFailure {
        AgentFailure {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub(crate) fn blocked(reason: &str, message: impl Into<String>) -> AgentFailure {
        AgentFailure::new(AgentErrorCode::Blocked, message).with_data(json!({ "reason": reason }))
    }

    pub(crate) fn with_data(mut self, data: Value) -> AgentFailure {
        self.data = Some(data);
        self
    }
}

pub(crate) fn validate_agent_input(
    mode: AgentMode,
    app: AppId,
    action: &str,
    input: &Map<String, Value>,
) -> Result<(AgentAction, bool), AgentFailure> {
    let invalid = |message: String| AgentFailure::new(AgentErrorCode::InvalidInput, message);
    let mode_name = mode.as_str();
    let command = spoken(action);
    let (Some(spec), Some(named)) = (CONTRACT.actions.get(action), AgentAction::named(action))
    else {
        return Err(invalid(format!(
            "There is no command {command}. Run minicode-cli help for the commands this session \
             has."
        )));
    };
    if let Some(only) = other_app_only(action, app) {
        return Err(other_app(&command, only, app));
    }
    if !spec.modes.iter().any(|allowed| allowed == mode_name) {
        return Err(not_permitted(command, &spec.modes));
    }
    for (key, value) in input {
        let Some(field) = spec.fields.get(key) else {
            let fields: Vec<String> = spec
                .fields
                .iter()
                .filter(|(_, field)| in_mode(field, mode_name))
                .map(|(name, _)| format!("--{name}"))
                .collect();
            let fields = if fields.is_empty() {
                "none".to_owned()
            } else {
                fields.join(", ")
            };
            return Err(invalid(format!(
                "{command} has no field --{key}. Its fields: {fields}. Example: {}",
                spec.example
            )));
        };
        if !in_mode(field, mode_name) {
            if mode == AgentMode::Operator {
                return Err(AgentFailure::new(
                    AgentErrorCode::Forbidden,
                    format!(
                        "{command} --{key} applies only to a session starting its own child \
                         agents. Run minicode-cli help {command} for this session's fields."
                    ),
                ));
            }
            let allowed = field.modes.clone().unwrap_or_default();
            return Err(not_permitted(format!("{command} --{key}"), &allowed));
        }
        if !matches_field(value, field) {
            let expected = match &field.allowed {
                Some(allowed) => format!(
                    "one of {}",
                    allowed
                        .iter()
                        .map(|value| value
                            .as_str()
                            .map_or_else(|| value.to_string(), str::to_owned))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => match field.kind.as_str() {
                    "object" => "a JSON object".to_owned(),
                    "stringArray" => "a JSON list of strings".to_owned(),
                    "objectArray" => "a JSON list of objects".to_owned(),
                    "nullableString" => "text or null".to_owned(),
                    kind => kind.to_owned(),
                },
            };
            let unparsed = match value {
                Value::String(text) if field.kind == "object" => {
                    serde_json::from_str::<Value>(text)
                        .err()
                        .map(|error| format!(" ({error})"))
                        .unwrap_or_default()
                }
                _ => String::new(),
            };
            return Err(invalid(format!(
                "Invalid --{key}: expected {expected}{unparsed}"
            )));
        }
    }
    let missing: Vec<String> = spec
        .fields
        .iter()
        .filter(|(key, field)| field.required && !input.contains_key(*key))
        .map(|(key, _)| format!("--{key}"))
        .collect();
    if !missing.is_empty() {
        return Err(invalid(format!(
            "Missing {}. Example: {}",
            missing.join(", "),
            spec.example
        )));
    }
    let has = |key: &String| input.contains_key(key);
    for variant in &spec.variants {
        if !variant
            .when
            .iter()
            .all(|(key, value)| input.get(key) == Some(value))
        {
            continue;
        }
        if !variant.required.iter().all(has) || variant.forbidden.iter().any(has) {
            return Err(invalid("Conflicting or missing response fields".to_owned()));
        }
        if let Some(one_of) = &variant.one_of
            && one_of.iter().filter(|keys| keys.iter().all(has)).count() != 1
        {
            return Err(invalid(
                "Exactly one response variant is required".to_owned(),
            ));
        }
        if variant
            .requires
            .iter()
            .any(|(key, needed)| has(key) && !needed.iter().all(has))
        {
            return Err(invalid("Missing response fields".to_owned()));
        }
    }
    Ok((named, spec.effectful))
}

fn in_mode(field: &FieldSpec, mode: &str) -> bool {
    field
        .modes
        .as_ref()
        .is_none_or(|modes| modes.iter().any(|allowed| allowed == mode))
}

fn matches_field(value: &Value, field: &FieldSpec) -> bool {
    let typed = match field.kind.as_str() {
        "object" => value.is_object(),
        "integer" => is_safe_integer(value),
        "stringArray" => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        "objectArray" => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_object)),
        "nullableString" => value.is_null() || value.is_string(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.is_number(),
        _ => false,
    };
    typed
        && field
            .allowed
            .as_ref()
            .is_none_or(|allowed| allowed.contains(value))
        && (field.format.as_deref() != Some("uuid") || value.as_str().is_some_and(is_uuid))
}

fn is_safe_integer(value: &Value) -> bool {
    const MAX_SAFE: i64 = (1 << 53) - 1;
    if let Some(n) = value.as_i64() {
        return (-MAX_SAFE..=MAX_SAFE).contains(&n);
    }
    if value.as_u64().is_some() {
        return false;
    }
    value
        .as_f64()
        .is_some_and(|n| n.fract() == 0.0 && n.abs() <= MAX_SAFE as f64)
}

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn catalog(mode: AgentMode, app: AppId) -> Vec<(&'static str, &'static Value)> {
    let mode_name = Value::String(mode.as_str().to_owned());
    CATALOG
        .get("actions")
        .and_then(Value::as_object)
        .map(|all| {
            all.iter()
                .filter(|(_, spec)| {
                    spec.get("modes")
                        .and_then(Value::as_array)
                        .is_some_and(|modes| modes.contains(&mode_name))
                        && spec
                            .get("app")
                            .and_then(Value::as_str)
                            .is_none_or(|only| only == app.as_str())
                })
                .map(|(name, spec)| (name.as_str(), spec))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn known(action: &str) -> Option<&'static str> {
    CATALOG
        .get("actions")
        .and_then(Value::as_object)
        .and_then(|all| all.keys().find(|name| *name == action))
        .map(String::as_str)
}

pub(crate) fn allows(mode: AgentMode, app: AppId, action: &str) -> bool {
    catalog(mode, app).iter().any(|(name, _)| *name == action)
}

fn summary(spec: &Value, mode: AgentMode) -> String {
    match spec.get("summary") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(by_mode)) => by_mode
            .get(mode.as_str())
            .or_else(|| by_mode.values().next())
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        _ => String::new(),
    }
}

pub(crate) fn commands(mode: AgentMode, app: AppId) -> Value {
    let commands: Vec<Value> = catalog(mode, app)
        .into_iter()
        .filter(|(name, _)| *name != "help")
        .map(|(name, spec)| {
            json!({
                "command": spoken(name),
                "does": summary(spec, mode),
                "example": spec["example"],
            })
        })
        .collect();
    Value::Array(commands)
}

pub(crate) fn command_help(
    mode: AgentMode,
    app: AppId,
    action: &str,
) -> Result<Value, AgentFailure> {
    let command = spoken(action);
    let Some(spec) = CATALOG.get("actions").and_then(|all| all.get(action)) else {
        let group = format!("{action} ");
        let listed: Vec<Value> = commands(mode, app)
            .as_array()
            .into_iter()
            .flatten()
            .filter(|listed| {
                listed["command"]
                    .as_str()
                    .is_some_and(|name| name.starts_with(&group))
            })
            .cloned()
            .collect();
        if !listed.is_empty() {
            let mut group = json!({ "group": action, "commands": listed });
            if let Some(examples) = CATALOG["groups"][action].get("examples") {
                group["examples"] = examples.clone();
            }
            return Ok(group);
        }
        return Err(AgentFailure::new(
            AgentErrorCode::InvalidInput,
            format!(
                "There is no command {command}. Run minicode-cli help for the commands this \
                 session has."
            ),
        ));
    };
    if let Some(only) = other_app_only(action, app) {
        return Err(other_app(&command, only, app));
    }
    if !allows(mode, app, action) {
        let allowed = CONTRACT
            .actions
            .get(action)
            .map(|spec| spec.modes.clone())
            .unwrap_or_default();
        return Err(not_permitted(command, &allowed));
    }
    let mode_name = Value::String(mode.as_str().to_owned());
    let mut fields = Map::new();
    if let Some(all) = spec.get("fields").and_then(Value::as_object) {
        for (name, field) in all {
            let allowed = field
                .get("modes")
                .and_then(Value::as_array)
                .is_none_or(|modes| modes.contains(&mode_name));
            if !allowed {
                continue;
            }
            let kind = match &field["enum"] {
                Value::Array(values) => values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("|"),
                _ => field["type"].as_str().unwrap_or("string").to_owned(),
            };
            let required = if field["required"] == true {
                ", required"
            } else {
                ""
            };
            let description = field["description"].as_str().unwrap_or_default();
            fields.insert(
                format!("--{name}"),
                Value::String(format!("{kind}{required}: {description}")),
            );
        }
    }
    Ok(json!({
        "command": command,
        "does": summary(spec, mode),
        "example": spec["example"],
        "returns": spec["returns"],
        "fields": fields,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use minicode_protocol::minibot::MINIBOT_APP;

    const MINICODE: AppId = AppId::new("minicode");

    #[test]
    fn a_full_disk_in_the_agents_store_reaches_the_agent_as_storage_full() {
        let full = minicode_platform::store::StoreError::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        ));
        let failure = AgentFailure::from(full);
        assert_eq!(failure.code, AgentErrorCode::Blocked);
        assert_eq!(
            failure
                .data
                .and_then(|data| data["reason"].as_str().map(str::to_owned)),
            Some("storage_full".to_owned())
        );
    }

    #[test]
    fn the_triggers_help_names_every_event_and_filter() {
        let help = CATALOG["actions"]["automations.save"]["fields"]["triggers"]["description"]
            .as_str()
            .unwrap();
        let mut names: Vec<&str> = vec!["actor", "labels", "ignoreBots", "ignoreDrafts"];
        for descriptor in [
            minicode_forges::github::DESCRIPTOR,
            minicode_forges::gitlab::DESCRIPTOR,
        ] {
            let words = descriptor.events;
            names.extend(words.all());
        }
        for name in names {
            assert!(help.contains(name), "{name} is not in: {help}");
        }
    }

    const AUTOMATIONS: [&str; 6] = [
        "automations list",
        "automations get",
        "automations save",
        "automations delete",
        "automations run",
        "automations runs",
    ];

    fn names(mode: AgentMode, app: AppId) -> Vec<String> {
        commands(mode, app)
            .as_array()
            .unwrap()
            .iter()
            .map(|command| command["command"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn help_lists_what_the_session_may_do_with_an_example_each() {
        let orchestrate = names(AgentMode::Orchestrate, MINICODE);
        let operator = names(AgentMode::Operator, MINICODE);
        let own = names(AgentMode::Own, MINICODE);
        for name in [
            "sessions start",
            "sessions send",
            "worktrees remove",
            "artifacts write",
        ] {
            assert!(orchestrate.contains(&name.to_owned()), "{name}");
            assert!(operator.contains(&name.to_owned()), "{name}");
        }
        for name in [
            "projects list",
            "sessions watch",
            "notes write",
            "folders move",
        ] {
            assert!(!orchestrate.contains(&name.to_owned()), "{name}");
            assert!(operator.contains(&name.to_owned()), "{name}");
        }
        assert_eq!(
            own,
            [
                "whoami",
                "sessions read",
                "artifacts write",
                "artifacts list",
                "artifacts read",
                "badge set",
                "badge clear",
                "visuals show"
            ]
        );
        assert!(!operator.iter().any(|name| name.contains("respond")));
        assert_eq!(orchestrate.len(), 25);
        assert_eq!(operator.len(), 37);
        for mode in [AgentMode::Orchestrate, AgentMode::Operator, AgentMode::Own] {
            for command in commands(mode, MINICODE).as_array().unwrap() {
                let example = command["example"].as_str().unwrap();
                let name = command["command"].as_str().unwrap();
                assert!(
                    example.starts_with(&format!("minicode-cli {name}")),
                    "{example}"
                );
                assert!(!command["does"].as_str().unwrap().is_empty(), "{name}");
            }
            let text = commands(mode, MINICODE).to_string().to_lowercase();
            assert!(!text.contains("orchestrat"), "{text}");
        }
    }

    #[test]
    fn command_help_shows_the_fields_of_the_mode_and_refusals_name_the_permission() {
        let start = command_help(AgentMode::Orchestrate, MINICODE, "sessions.start").unwrap();
        let fields = start["fields"].as_object().unwrap();
        assert!(
            fields["--prompt"]
                .as_str()
                .unwrap()
                .starts_with("string, required:")
        );
        assert!(fields.contains_key("--allowAgents"));
        for field in ["--projectCwd", "--workspaceMode", "--worktreeBase"] {
            assert!(fields.contains_key(field), "{field}");
        }
        for field in ["--runtimeMode", "--watch", "--draft", "--reveal"] {
            assert!(!fields.contains_key(field), "{field}");
        }
        for action in ["worktrees.list", "worktrees.create", "worktrees.remove"] {
            let help = command_help(AgentMode::Orchestrate, MINICODE, action).unwrap();
            assert!(help["fields"].get("--projectCwd").is_some(), "{help}");
        }
        let operator = command_help(AgentMode::Operator, MINICODE, "sessions.start").unwrap();
        assert!(operator["fields"].get("--projectCwd").is_some());
        assert!(operator["fields"].get("--allowAgents").is_none());
        let refused = command_help(AgentMode::Own, MINICODE, "sessions.start").unwrap_err();
        assert_eq!(refused.code, AgentErrorCode::Forbidden);
        assert_eq!(refused.data.unwrap()["permission"], "start-agents");
        let refused = validate_agent_input(
            AgentMode::Orchestrate,
            MINICODE,
            "projects.list",
            &Map::new(),
        )
        .unwrap_err();
        assert_eq!(refused.code, AgentErrorCode::Forbidden);
        assert_eq!(refused.data.unwrap()["permission"], "operator");
    }

    #[test]
    fn flag_values_take_their_field_types_and_refusals_say_what_works() {
        let mut input = Map::new();
        input.insert("sessionId".into(), json!("s1"));
        input.insert("limit".into(), json!("2"));
        input.insert("before".into(), json!("42"));
        coerce("sessions.read", &mut input);
        assert_eq!(input["limit"], json!(2));
        assert_eq!(input["before"], json!("42"));
        validate_agent_input(AgentMode::Orchestrate, MINICODE, "sessions.read", &input).unwrap();
        let mut unknown = Map::new();
        unknown.insert("prompt".into(), json!("Go"));
        unknown.insert("brief".into(), json!("x"));
        let refused =
            validate_agent_input(AgentMode::Orchestrate, MINICODE, "sessions.start", &unknown)
                .unwrap_err();
        assert_eq!(refused.code, AgentErrorCode::InvalidInput);
        assert!(
            refused.message.contains("no field --brief"),
            "{}",
            refused.message
        );
        assert!(refused.message.contains("--prompt"), "{}", refused.message);
        let refused = validate_agent_input(
            AgentMode::Orchestrate,
            MINICODE,
            "sessions.send",
            &Map::new(),
        )
        .unwrap_err();
        assert!(
            refused
                .message
                .starts_with("Missing --prompt, --sessionId. Example: minicode-cli sessions send"),
            "{}",
            refused.message
        );
        assert_eq!(action_name("sessions  start"), "sessions.start");
    }

    #[test]
    fn group_help_lists_the_groups_commands_of_the_mode() {
        let listed = |mode| -> Vec<String> {
            command_help(mode, MINICODE, "sessions").unwrap()["commands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|command| command["command"].as_str().unwrap().to_owned())
                .collect()
        };
        let orchestrate = listed(AgentMode::Orchestrate);
        assert!(
            orchestrate.contains(&"sessions start".to_owned()),
            "{orchestrate:?}"
        );
        assert!(orchestrate.iter().all(|name| name.starts_with("sessions ")));
        assert!(!orchestrate.contains(&"sessions watch".to_owned()));
        assert!(listed(AgentMode::Operator).contains(&"sessions watch".to_owned()));
        assert!(command_help(AgentMode::Own, MINICODE, "nothing").is_err());
    }

    #[test]
    fn automation_commands_serve_both_apps_agents() {
        for mode in [AgentMode::Orchestrate, AgentMode::Operator] {
            for app in [MINICODE, MINIBOT_APP] {
                let listed = names(mode, app);
                for name in AUTOMATIONS {
                    assert!(listed.contains(&name.to_owned()), "{name}");
                }
                let group = command_help(mode, app, "automations").unwrap();
                assert_eq!(
                    group["commands"].as_array().unwrap().len(),
                    AUTOMATIONS.len()
                );
                validate_agent_input(mode, app, "automations.list", &Map::new()).unwrap();
            }
        }
        for app in [MINICODE, MINIBOT_APP] {
            assert!(!names(AgentMode::Own, app).contains(&"automations list".to_owned()));
            let refused =
                validate_agent_input(AgentMode::Own, app, "automations.list", &Map::new())
                    .unwrap_err();
            assert_eq!(refused.code, AgentErrorCode::Forbidden, "{refused:?}");
            assert_eq!(refused.data.unwrap()["permission"], "start-agents");
        }
    }

    #[test]
    fn badge_commands_serve_only_minicode_sessions() {
        let mut input = Map::new();
        input.insert("key".into(), json!("role"));
        input.insert("text".into(), json!("captain"));
        for mode in [AgentMode::Own, AgentMode::Orchestrate, AgentMode::Operator] {
            assert!(names(mode, MINICODE).contains(&"badge set".to_owned()));
            assert!(!names(mode, MINIBOT_APP).contains(&"badge set".to_owned()));
            validate_agent_input(mode, MINICODE, "badge.set", &input).unwrap();
            let refused = validate_agent_input(mode, MINIBOT_APP, "badge.set", &input).unwrap_err();
            assert_eq!(refused.code, AgentErrorCode::Forbidden);
            assert_eq!(refused.data.unwrap()["reason"], "minicode_app_only");
        }
    }

    #[test]
    fn automation_save_takes_a_pause_and_triggers_as_a_flag_gives_them() {
        let mut pause = Map::new();
        pause.insert("id".into(), json!("x"));
        pause.insert("enabled".into(), json!("false"));
        coerce("automations.save", &mut pause);
        assert_eq!(pause["enabled"], json!(false));
        validate_agent_input(AgentMode::Orchestrate, MINICODE, "automations.save", &pause).unwrap();
        let mut triggers = Map::new();
        triggers.insert("triggers".into(), json!(r#"[{"kind": "time"}]"#));
        coerce("automations.save", &mut triggers);
        assert_eq!(triggers["triggers"], json!([{ "kind": "time" }]));
        validate_agent_input(
            AgentMode::Orchestrate,
            MINICODE,
            "automations.save",
            &triggers,
        )
        .unwrap();
        let mut wrong = Map::new();
        wrong.insert("triggers".into(), json!(["time"]));
        let refused =
            validate_agent_input(AgentMode::Orchestrate, MINICODE, "automations.save", &wrong)
                .unwrap_err();
        assert_eq!(refused.code, AgentErrorCode::InvalidInput);
    }
}
