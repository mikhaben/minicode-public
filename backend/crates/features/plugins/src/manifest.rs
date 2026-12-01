use std::collections::BTreeSet;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use minicode_protocol::plugins::{PLUGIN_ID_BYTES, PluginBadge, is_plugin_id};

use crate::badges::badge_key;

pub(crate) const MANIFEST_FILE: &str = "minicode-plugin.json";

pub(crate) const BADGES_PER_PLUGIN: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub badges: Vec<PluginBadge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
    badges: Vec<RawBadge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBadge {
    key: String,
    command: Vec<String>,
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(crate) fn parse(folder_name: &str, bytes: &[u8]) -> Result<Manifest, String> {
    let raw: RawManifest =
        serde_json::from_slice(bytes).map_err(|error| format!("{MANIFEST_FILE}: {error}"))?;
    if !is_plugin_id(&raw.id) {
        return Err(format!(
            "id {:?} isn't 1 to {PLUGIN_ID_BYTES} of a-z, 0-9 and '-', starting with a letter or \
             digit",
            raw.id
        ));
    }
    if raw.id != folder_name {
        return Err(format!(
            "id {:?} differs from its folder's name {folder_name:?}; they must be equal",
            raw.id
        ));
    }
    if raw.badges.is_empty() || raw.badges.len() > BADGES_PER_PLUGIN {
        return Err(format!(
            "badges holds {}; a plugin declares 1 to {BADGES_PER_PLUGIN}",
            raw.badges.len()
        ));
    }
    let mut keys = BTreeSet::new();
    let mut badges = Vec::with_capacity(raw.badges.len());
    for (index, badge) in raw.badges.into_iter().enumerate() {
        let key = badge_key(&badge.key)
            .map_err(|error| format!("badges[{index}].key: {}", error.message))?;
        if !keys.insert(key.clone()) {
            return Err(format!(
                "badges[{index}].key {key:?} repeats an earlier badge's key; each key is used once"
            ));
        }
        if badge.command.first().is_none_or(String::is_empty) {
            return Err(format!(
                "badges[{index}].command is empty; it is the program to run and its arguments"
            ));
        }
        badges.push(PluginBadge {
            key,
            command: badge.command,
        });
    }
    Ok(Manifest {
        id: raw.id,
        name: raw.name,
        version: raw.version,
        description: raw.description,
        badges,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn manifest(value: serde_json::Value) -> Result<Manifest, String> {
        parse("git-status", value.to_string().as_bytes())
    }

    fn valid() -> serde_json::Value {
        json!({ "id": "git-status", "name": "Git status", "version": "1.0.0",
            "badges": [{ "key": "changes", "command": ["./changes.sh", "--short"] }] })
    }

    #[test]
    fn a_manifest_keeps_its_badges_and_commands_as_written() {
        let parsed = manifest(valid()).unwrap();
        assert_eq!(parsed.id, "git-status");
        assert_eq!(parsed.description, None);
        assert_eq!(
            parsed.badges,
            [PluginBadge {
                key: "changes".to_owned(),
                command: vec!["./changes.sh".to_owned(), "--short".to_owned()],
            }]
        );
    }

    #[test]
    fn each_refusal_names_its_field() {
        let badge = json!({ "key": "a", "command": ["./a"] });
        let with = |key: &str, value: serde_json::Value| {
            let mut changed = valid();
            changed[key] = value;
            changed
        };
        for (value, field) in [
            (
                with("homepage", json!("https://example.invalid")),
                "homepage",
            ),
            (with("id", json!("other")), "id"),
            (with("id", json!("Git-Status")), "id"),
            (with("badges", json!([])), "badges"),
            (
                with("badges", json!([badge, badge, badge, badge, badge])),
                "badges",
            ),
            (
                with("badges", json!([{ "key": "a", "command": [] }])),
                "badges[0].command",
            ),
            (
                with("badges", json!([{ "key": "a", "command": [""] }])),
                "badges[0].command",
            ),
            (
                with("badges", json!([{ "key": "a.b", "command": ["./a"] }])),
                "badges[0].key",
            ),
            (
                with("badges", json!([badge, { "key": "a", "command": ["./b"] }])),
                "badges[1].key",
            ),
            (
                with(
                    "badges",
                    json!([{ "key": "a", "command": ["./a"], "shell": true }]),
                ),
                "shell",
            ),
        ] {
            let problem = manifest(value.clone()).unwrap_err();
            assert!(problem.contains(field), "{field} in {problem}");
        }
        assert!(
            parse("git-status", b"{")
                .unwrap_err()
                .starts_with(MANIFEST_FILE)
        );
    }

    #[test]
    fn the_digest_is_lowercase_hex_sha256_of_the_bytes() {
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn plugin_ids_and_digests_follow_their_grammar() {
        use minicode_protocol::plugins::is_manifest_digest;
        for id in ["git-status", "a", "0", &"a".repeat(24)] {
            assert!(is_plugin_id(id), "{id}");
        }
        for id in ["", "-a", "A", "a_b", "a.b", &"a".repeat(25)] {
            assert!(!is_plugin_id(id), "{id}");
        }
        assert!(is_manifest_digest(&digest(b"x")));
        for digest in [
            "".to_owned(),
            "0A".repeat(32),
            "0a".repeat(31),
            "g".repeat(64),
        ] {
            assert!(!is_manifest_digest(&digest), "{digest}");
        }
    }
}
