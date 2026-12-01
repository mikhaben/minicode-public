use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::session::{self, Opening, Spawner};
use super::{config_dir, fresh_session_id, transcript_dir};
use minicode_harness::api::{
    HarnessError, InPlaceFields, OpenedSession, TextRunRequest, TextRunSignal, TextRunner,
    TurnConfig, TurnInput,
};
use minicode_harness::shared::text_run;
use minicode_protocol::sessions::RuntimeMode;

const TURN_ID: &str = "text-run";

pub(super) struct ClaudeText;

#[async_trait]
impl TextRunner for ClaudeText {
    async fn run(
        &self,
        req: TextRunRequest,
        signals: mpsc::Sender<TextRunSignal>,
    ) -> Result<String, HarnessError> {
        let config = TurnConfig {
            model: req.model,
            model_settings: req.settings,
            runtime_mode: RuntimeMode::Supervised,
        };
        let env = req.env;
        let spawner = Spawner {
            objectives_file: None,
            config_dir: config_dir(&env),
            transcripts: transcript_dir(&env, &req.cwd),
            cwd: req.cwd,
            binary: req.binary,
            env,
            guard: req.guard,
            user_hooks: false,
            disable_subagents: false,
            isolated: true,
            in_place: InPlaceFields::default(),
            agent_socket: None,
            edits: None,
        };
        let stop = req.cancel.child_token();
        text_run::bounded(
            req.timeout,
            &stop,
            "Claude Code's text run",
            run_once(spawner, &config, req.prompt, &stop, &signals),
        )
        .await
    }
}

async fn run_once(
    spawner: Spawner,
    config: &TurnConfig,
    prompt: String,
    stop: &CancellationToken,
    out: &mpsc::Sender<TextRunSignal>,
) -> Result<String, HarnessError> {
    let opening = Opening {
        objectives_delivered: None,
        terminate: stop,
        config,
        instructions: None,
        resume_required: false,
        restore: None,
    };
    let OpenedSession {
        session,
        mut signals,
        ..
    } = session::open(spawner, opening, &fresh_session_id(), false).await?;
    let input = TurnInput {
        run_id: TURN_ID.into(),
        text: prompt,
        attachments: Vec::new(),
        config: config.clone(),
        instructions: None,
        objectives: None,
    };
    text_run::one_turn(
        session.as_ref(),
        &mut signals,
        input,
        out,
        false,
        |text| async move {
            if text.trim().is_empty() {
                Err(HarnessError::Failed {
                    message: "Claude Code returned no text".into(),
                })
            } else {
                Ok(text.trim().to_owned())
            }
        },
    )
    .await
}
