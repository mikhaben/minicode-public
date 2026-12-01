use crate::flow::{Flow, Follower, command, create};
use crate::support::fake::Fake;
use crate::support::provider::FakeProvider;
use crate::support::server_error;
use minicode_client::RawRequest;
use minicode_kernel::CommandId;
use minicode_kernel::error::ErrorCode;
use minicode_protocol::sessions::{
    Block, HostSession, SessionStatus, SessionsCreate, SessionsSend,
};
use serde_json::json;

const PAST_RESET_MS: i64 = 1_000_000_000_000;

fn continues(value: &HostSession) -> usize {
    value
        .session
        .blocks
        .iter()
        .filter(|block| {
            matches!(&***block, Block::User(user)
                if user.text == "Continue from where you left off.")
        })
        .count()
}

async fn paused_until_the_user_resumes(flow: &Flow, session: &str, said: &str, reply: &str) {
    let client = flow.daemon.connect().await;
    let mut follower = Follower::new(&client, session).await;
    let send = json!({ "sessionId": session, "text": "Work" });
    command::<SessionsSend>(&client, "send", send)
        .await
        .unwrap();
    let paused = follower
        .until("the refused turn settled", |value| {
            value.status == SessionStatus::Idle && value.session.usage_limit.is_some()
        })
        .await;
    assert_eq!(
        paused
            .session
            .usage_limit
            .as_ref()
            .and_then(|limit| limit.resets_at),
        Some(PAST_RESET_MS)
    );
    assert_eq!(
        serde_json::to_value(paused.session.usage_limit.as_ref().unwrap()).unwrap(),
        json!({ "resetsAt": PAST_RESET_MS })
    );
    let forbidden_timer = server_error(
        client
            .request(RawRequest {
                method: "sessions.usageLimit.update".to_owned(),
                params: json!({"sessionId": session, "dismiss": true, "resumeAtReset": true}),
                command_id: Some(CommandId("retired-action".to_owned())),
                env: None,
            })
            .await,
    );
    assert_eq!(forbidden_timer.code, ErrorCode::BadRequest);
    let turn = paused
        .session
        .blocks
        .iter()
        .find_map(|block| match &**block {
            Block::User(user) => user.turn.clone(),
            _ => None,
        })
        .expect("the refused turn's record");
    assert_eq!(turn.error, None, "a refused turn is paused, not failed");
    let says = |text: &str| {
        paused.session.blocks.iter().any(|block| match &**block {
            Block::System(line) => line.text == text,
            Block::Assistant(line) => line.text == text,
            _ => false,
        })
    };
    assert!(
        says(said),
        "the transcript no longer says why the turn stopped"
    );

    assert_eq!(continues(paused), 0);
    let resume = json!({ "sessionId": session, "text": "Continue from where you left off." });
    command::<SessionsSend>(&client, "resume", resume)
        .await
        .unwrap();
    let value =
        follower
            .until("the explicit resume", |value| {
                value.status == SessionStatus::Idle
                    && value.session.blocks.iter().any(
                        |block| matches!(&**block, Block::Assistant(said) if said.text == reply),
                    )
            })
            .await;
    assert_eq!(continues(value), 1, "the user resumed only once");
    assert_eq!(value.session.usage_limit, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_codex_refusal_keeps_its_deadline_and_waits_for_resume() {
    let provider_http = FakeProvider::start().await;
    let base = provider_http.base();
    let mut flow = Flow::with_fake(
        Fake::new("codex", &["sessions/usage-limited-codex.jsonl"]),
        &[
            ("MINICODE_FAKE_VERSION_CODEX", "codex-cli 0.125.0"),
            ("MINICODE_TEST_PROVIDER_BASE", &base),
        ],
    );
    let client = flow.daemon.connect().await;
    let project = flow.open_project(&client).await;
    let params = json!({ "projectId": project.id, "harness": "codex",
        "model": "codex:gpt-5.6", "runtimeMode": "supervised" });
    let session = command::<SessionsCreate>(&client, "create", params)
        .await
        .unwrap()
        .session_id;
    paused_until_the_user_resumes(
        &flow,
        &session,
        "You've hit your usage limit.",
        "Picking up",
    )
    .await;
    flow.daemon.stop();
    provider_http.assert_no_requests();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_claude_refusal_keeps_its_deadline_and_waits_for_resume() {
    let provider_http = FakeProvider::start().await;
    let base = provider_http.base();
    let mut flow = Flow::with_fake(
        Fake::new("claude", &["sessions/usage-limited-claude.jsonl"]),
        &[("MINICODE_TEST_PROVIDER_BASE", &base)],
    );
    let client = flow.daemon.connect().await;
    let project = flow.open_project(&client).await;
    let session = create(&client, "create-1", &project).await;
    paused_until_the_user_resumes(
        &flow,
        &session,
        "You've hit your limit · resets 3am (Europe/Sofia)",
        "3, 4, 5.",
    )
    .await;
    flow.daemon.stop();
    provider_http.assert_no_requests();
}
