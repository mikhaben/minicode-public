use std::path::PathBuf;

use minicode_kernel::{EnvMap, GuardConfig};
use minicode_protocol::sessions::ModelProvider;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogContext {
    pub binary: PathBuf,
    pub env: EnvMap,
    pub cwd: PathBuf,
    pub guard: GuardConfig,
    pub state_dir: PathBuf,
}

pub type ModelCatalog = Vec<ModelInfo>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub provider: Option<ModelProvider>,
    pub hidden: bool,
    pub default: bool,
    pub context_window: Option<u64>,
    pub settings: Vec<ModelSetting>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSetting {
    pub id: String,
    pub label: String,
    pub kind: SettingKind,
    pub default: String,
    pub options: Vec<SettingChoice>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    Select,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChoice {
    pub value: String,
    pub label: String,
}
