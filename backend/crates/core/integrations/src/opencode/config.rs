use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use minicode_harness::shared::jsonc::parse_jsonc;
use minicode_harness::shared::mcp::project_folders;
use minicode_kernel::EnvMap;

const CONFIG_CONTENT: &str = "OPENCODE_CONFIG_CONTENT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    User,
    Project,
}

impl Scope {
    pub(super) fn name(self) -> &'static str {
        match self {
            Scope::User => "user",
            Scope::Project => "project",
        }
    }
}

const FOLDER_FILES: [&str; 2] = ["opencode.json", "opencode.jsonc"];

pub(super) fn config_dir(env: &EnvMap, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = variable(env, "OPENCODE_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    variable(env, "XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".config")))
        .map(|config| config.join("opencode"))
}

pub(super) fn config_files(
    env: &EnvMap,
    home: Option<&Path>,
    project: Option<&Path>,
) -> Vec<(PathBuf, Scope)> {
    let mut files = Vec::new();
    if let Some(dir) = config_dir(env, home) {
        files.extend(FOLDER_FILES.map(|name| (dir.join(name), Scope::User)));
    }
    if let Some(path) = variable(env, "OPENCODE_CONFIG") {
        files.push((PathBuf::from(path), Scope::User));
    }
    let folders = match project {
        Some(project) if !project_config_off(env) => project_folders(project, home),
        _ => Vec::new(),
    };
    for folder in folders.iter().rev() {
        files.extend(FOLDER_FILES.map(|name| (folder.join(name), Scope::Project)));
    }
    let mut dirs: Vec<(PathBuf, Scope)> = Vec::new();
    if let Some(home) = home {
        dirs.push((home.join(".opencode"), Scope::User));
    }
    dirs.extend(
        folders
            .iter()
            .rev()
            .map(|folder| (folder.join(".opencode"), Scope::Project)),
    );
    for (dir, scope) in dirs {
        files.extend(FOLDER_FILES.map(|name| (dir.join(name), scope)));
    }
    let mut seen = std::collections::HashSet::new();
    files.retain(|(path, _)| seen.insert(path.clone()));
    files
}

pub(super) fn variable(env: &EnvMap, name: &str) -> Option<String> {
    env.0
        .get(std::ffi::OsStr::new(name))
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub(super) fn project_config_off(env: &EnvMap) -> bool {
    [
        "OPENCODE_CONFIG_PROJECT_DISABLE",
        "OPENCODE_DISABLE_PROJECT_CONFIG",
    ]
    .iter()
    .find_map(|name| env.0.get(std::ffi::OsStr::new(name)))
    .and_then(|value| value.to_str())
    .is_some_and(|value| {
        let value = value.to_ascii_lowercase();
        value == "true" || value == "1"
    })
}

pub(super) fn deny_subagents(env: &mut EnvMap) -> Result<(), String> {
    let rule = json!({"action": "subagent", "resource": "*", "effect": "deny"});
    let refused = |why: &str| {
        format!("{CONFIG_CONTENT} {why}, so OpenCode's subagent tool can't be turned off")
    };
    let mut content = match env.0.get(std::ffi::OsStr::new(CONFIG_CONTENT)) {
        None => json!({}),
        Some(value) => {
            let text = value.to_str().ok_or_else(|| refused("isn't valid text"))?;
            parse_jsonc(text).map_err(|_| refused("isn't JSON"))?
        }
    };
    let Value::Object(fields) = &mut content else {
        return Err(refused("isn't a JSON object"));
    };
    match fields
        .entry("permissions")
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        Value::Array(rules) => rules.push(rule),
        _ => return Err(refused("has `permissions` that aren't a list")),
    }
    env.0
        .insert(CONFIG_CONTENT.into(), content.to_string().into());
    Ok(())
}

pub(super) fn add_plugin(env: &mut EnvMap, dir: &Path) -> Result<(), String> {
    let refused =
        |why: &str| format!("{CONFIG_CONTENT} {why}, so Minicode can't record OpenCode's edits");
    let mut content = match env.0.get(std::ffi::OsStr::new(CONFIG_CONTENT)) {
        None => json!({}),
        Some(value) => {
            let text = value.to_str().ok_or_else(|| refused("isn't valid text"))?;
            parse_jsonc(text).map_err(|_| refused("isn't JSON"))?
        }
    };
    let Value::Object(fields) = &mut content else {
        return Err(refused("isn't a JSON object"));
    };
    match fields
        .entry("plugins")
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        Value::Array(plugins) => plugins.push(Value::String(dir.to_string_lossy().into_owned())),
        _ => return Err(refused("has `plugins` that aren't a list")),
    }
    env.0
        .insert(CONFIG_CONTENT.into(), content.to_string().into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> EnvMap {
        let mut env = EnvMap::default();
        for (name, value) in pairs {
            env.0.insert((*name).into(), (*value).into());
        }
        env
    }

    #[test]
    fn opencode_config_dir_replaces_the_global_folder() {
        let home = Path::new("/home/u");
        let moved = env(&[("OPENCODE_CONFIG_DIR", "/cfg"), ("XDG_CONFIG_HOME", "/xdg")]);
        let users: Vec<PathBuf> = config_files(&moved, Some(home), None)
            .into_iter()
            .filter(|(_, scope)| *scope == Scope::User)
            .map(|(path, _)| path)
            .collect();
        assert_eq!(
            users,
            [
                "/cfg/opencode.json",
                "/cfg/opencode.jsonc",
                "/home/u/.opencode/opencode.json",
                "/home/u/.opencode/opencode.jsonc",
            ]
            .map(PathBuf::from)
        );
        let default = config_files(&env(&[]), Some(home), None);
        assert_eq!(
            default[..2]
                .iter()
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>(),
            [
                "/home/u/.config/opencode/opencode.json",
                "/home/u/.config/opencode/opencode.jsonc"
            ]
            .map(PathBuf::from)
        );
        let every = config_files(&moved, Some(home), None);
        assert!(
            every
                .iter()
                .all(|(path, _)| path.file_name() != Some(std::ffi::OsStr::new("config.json"))),
            "{every:?}"
        );
    }

    #[test]
    fn the_newer_project_switch_wins() {
        assert!(project_config_off(&env(&[(
            "OPENCODE_CONFIG_PROJECT_DISABLE",
            "TRUE"
        )])));
        assert!(!project_config_off(&env(&[
            ("OPENCODE_CONFIG_PROJECT_DISABLE", "false"),
            ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
        ])));
        assert!(project_config_off(&env(&[(
            "OPENCODE_DISABLE_PROJECT_CONFIG",
            "1"
        )])));
    }

    fn content(env: &EnvMap) -> Value {
        let text = env.0.get(std::ffi::OsStr::new(CONFIG_CONTENT)).unwrap();
        serde_json::from_str(text.to_str().unwrap()).unwrap()
    }

    #[test]
    fn the_subagent_deny_goes_last_in_the_inline_config() {
        let deny = json!({"action": "subagent", "resource": "*", "effect": "deny"});
        let mut empty = EnvMap::default();
        deny_subagents(&mut empty).unwrap();
        assert_eq!(content(&empty), json!({"permissions": [deny]}));

        let theirs = json!({"action": "subagent", "resource": "*", "effect": "allow"});
        let mut users = env(&[(
            CONFIG_CONTENT,
            r#"{
                // their own
                "mcp": {"servers": {"local": {"type": "local", "command": ["fake"]}}},
                "permissions": [{"action": "subagent", "resource": "*", "effect": "allow"}],
            }"#,
        )]);
        deny_subagents(&mut users).unwrap();
        let merged = content(&users);
        assert_eq!(merged["permissions"], json!([theirs, deny]));
        assert_eq!(
            merged["mcp"]["servers"]["local"]["command"],
            json!(["fake"])
        );
    }

    #[test]
    fn content_the_deny_cant_join_fails_the_launch() {
        for text in [
            "not json",
            "[]",
            r#"{"permissions": {"subagent": "allow"}}"#,
        ] {
            let mut bad = env(&[(CONFIG_CONTENT, text)]);
            let error = deny_subagents(&mut bad).unwrap_err();
            assert!(
                error.ends_with("so OpenCode's subagent tool can't be turned off"),
                "{text}: {error}"
            );
            assert_eq!(
                bad.0.get(std::ffi::OsStr::new(CONFIG_CONTENT)).unwrap(),
                text,
                "{text}"
            );
        }
    }
}
