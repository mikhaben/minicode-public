use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::backend::NoParams;
use crate::{Attrs, Method};

pub const PLUGIN_ID_BYTES: usize = 24;

pub const MANIFEST_DIGEST_CHARS: usize = 64;

pub fn is_plugin_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    let first = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    first
        && id.len() <= PLUGIN_ID_BYTES
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub fn is_manifest_digest(digest: &str) -> bool {
    digest.len() == MANIFEST_DIGEST_CHARS
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub struct EnabledPlugin {
    pub id: String,
    pub digest: String,
}

pub struct PluginsList;

impl Method for PluginsList {
    const NAME: &'static str = "plugins.list";
    const ATTRS: Attrs = Attrs::SHARED;
    type Params = NoParams;
    type Result = PluginsListResult;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginsListResult {
    pub folder: String,
    pub plugins: Vec<PluginInfo>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub badges: Vec<PluginBadge>,
    pub digest: String,
    pub enabled: bool,
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<PluginRunError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginBadge {
    pub key: String,
    pub command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginRunError {
    pub at: i64,
    pub badge_key: String,
    pub message: String,
}
