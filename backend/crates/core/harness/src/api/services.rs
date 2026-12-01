use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{CatalogContext, HarnessError, HarnessEvent};
use minicode_kernel::{EnvMap, GuardConfig, SessionId};
use minicode_protocol::sessions::TasksBlock;

#[async_trait]
pub trait NativeCommands: Send + Sync {
    async fn discover(&self, ctx: CatalogContext) -> Result<Vec<NativeCommand>, HarnessError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCommand {
    pub name: String,
    pub description: Option<String>,
    pub hint: Option<String>,
}

#[async_trait]
pub trait TextRunner: Send + Sync {
    async fn run(
        &self,
        req: TextRunRequest,
        signals: mpsc::Sender<TextRunSignal>,
    ) -> Result<String, HarnessError>;
}

pub const TEXT_RUN_ENV: &str = "MINICODE_TEXT_RUN";

#[derive(Debug, Clone)]
pub struct TextRunRequest {
    pub cwd: PathBuf,
    pub binary: PathBuf,
    pub env: EnvMap,
    pub prompt: String,
    pub model: Option<String>,
    pub settings: BTreeMap<String, String>,
    pub thread: Option<String>,
    pub ephemeral: bool,
    pub timeout: Duration,
    pub cancel: CancellationToken,
    pub guard: GuardConfig,
    pub state_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "almost every signal is an `Event`; boxing it would allocate per event to shrink the one thread"
)]
pub enum TextRunSignal {
    Event(HarnessEvent),
    Thread(String),
}

#[async_trait]
pub trait HistoryReader: Send + Sync {
    async fn shell_commands(
        &self,
        ctx: HistoryContext,
        provider_session: &str,
        tool_ids: &[String],
    ) -> Result<BTreeMap<String, String>, HarnessError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryContext {
    pub root: PathBuf,
}

#[async_trait]
pub trait GeneratedMediaSink: Send + Sync + fmt::Debug {
    async fn save_png(
        &self,
        session_id: &SessionId,
        data: &str,
        name: &str,
    ) -> Result<SavedImage, String>;
    async fn discard(&self, session_id: &SessionId, blob_ids: &[String]);
}

pub type MediaSink = Option<Arc<dyn GeneratedMediaSink>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedImage {
    pub blob_id: String,
    pub mime_type: &'static str,
    pub size: u64,
}

pub const CLI_ENDPOINT_ENV: &str = "MINICODE_PUBLIC_CLI_ENDPOINT";
pub const CLI_TOKEN_ENV: &str = "MINICODE_PUBLIC_CLI_TOKEN";

pub fn apply_grant_env(env: &mut EnvMap, grant: &AgentGrant) {
    let mut path = grant.bin_dir.clone().into_os_string();
    if let Some(rest) = env
        .0
        .get(OsStr::new("PATH"))
        .filter(|rest| !rest.is_empty())
    {
        path.push(":");
        path.push(rest);
    }
    env.0.insert("PATH".into(), path);
    env.0
        .insert(CLI_ENDPOINT_ENV.into(), grant.endpoint.clone().into());
    env.0
        .insert(CLI_TOKEN_ENV.into(), grant.token.clone().into());
}

#[derive(Clone, PartialEq, Eq)]
pub struct AgentGrant {
    pub endpoint: String,
    pub token: String,
    pub bin_dir: PathBuf,
}

impl fmt::Debug for AgentGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentGrant")
            .field("endpoint", &self.endpoint)
            .field("token", &"<redacted>")
            .field("bin_dir", &self.bin_dir)
            .finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreState {
    pub task_lists: Vec<TasksBlock>,
}

#[cfg(test)]
mod grant_tests {
    use super::*;

    fn grant() -> AgentGrant {
        AgentGrant {
            endpoint: "/data/server/host.sock".into(),
            token: "grant-token".into(),
            bin_dir: PathBuf::from("/data/runtime/bin"),
        }
    }

    fn var<'a>(env: &'a EnvMap, key: &str) -> Option<&'a str> {
        env.0.get(OsStr::new(key)).and_then(|value| value.to_str())
    }

    #[test]
    fn the_grant_puts_the_cli_first_on_path_with_its_endpoint_and_token() {
        let mut env = EnvMap::default();
        env.0.insert("PATH".into(), "/usr/bin:/bin".into());
        apply_grant_env(&mut env, &grant());
        assert_eq!(var(&env, "PATH"), Some("/data/runtime/bin:/usr/bin:/bin"));
        assert_eq!(var(&env, CLI_ENDPOINT_ENV), Some("/data/server/host.sock"));
        assert_eq!(var(&env, CLI_TOKEN_ENV), Some("grant-token"));
        for empty in [None, Some("")] {
            let mut env = EnvMap::default();
            if let Some(path) = empty {
                env.0.insert("PATH".into(), path.into());
            }
            apply_grant_env(&mut env, &grant());
            assert_eq!(var(&env, "PATH"), Some("/data/runtime/bin"), "{empty:?}");
        }
    }

    #[test]
    fn a_grant_prints_no_token() {
        let printed = format!("{:?}", grant());
        assert!(!printed.contains("grant-token"), "{printed}");
    }
}
