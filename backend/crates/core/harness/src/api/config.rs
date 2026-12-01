use std::collections::BTreeMap;
use std::path::PathBuf;

use minicode_protocol::sessions::RuntimeMode;

pub const OBJECTIVES_REMOVED: &str =
    "<minicode kind=\"objectives\">\nThe owner removed this session's objectives.\n</minicode>";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnConfig {
    pub model: Option<String>,
    pub model_settings: BTreeMap<String, String>,
    pub runtime_mode: RuntimeMode,
}

impl Default for TurnConfig {
    fn default() -> Self {
        Self {
            model: None,
            model_settings: BTreeMap::new(),
            runtime_mode: RuntimeMode::Supervised,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InPlaceFields {
    pub model: bool,
    pub model_settings: bool,
    pub runtime_mode: bool,
    pub instructions: bool,
}

impl InPlaceFields {
    pub fn keeps(
        &self,
        running: &TurnConfig,
        running_instructions: Option<&str>,
        next: &TurnConfig,
        next_instructions: Option<&str>,
    ) -> bool {
        (self.model || running.model == next.model)
            && (self.model_settings || running.model_settings == next.model_settings)
            && (self.runtime_mode || running.runtime_mode == next.runtime_mode)
            && (self.instructions || running_instructions == next_instructions)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Audio,
    File,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnAttachment {
    pub name: String,
    pub mime_type: String,
    pub kind: AttachmentKind,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnInput {
    pub run_id: String,
    pub text: String,
    pub attachments: Vec<TurnAttachment>,
    pub config: TurnConfig,
    pub instructions: Option<String>,
    pub objectives: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteerInput {
    pub text: String,
    pub attachments: Vec<TurnAttachment>,
}
