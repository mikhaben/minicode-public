use std::time::Duration;

use minicode_harness::api::{Admission, HarnessEvent, HarnessSignal};
use minicode_kernel::ManualClock;
use minicode_protocol::sessions::{Block, HostSession, SessionsUsageLimitUpdate};
use minicode_sessions::core::RECHECK;
use minicode_testkit::{ScriptStep, ScriptedHarness};
use serde_json::json;

use super::{Engine, Fixture, Wiring, completed, run, submits};
use crate::flow::idle;

const CONTINUE: &str = "Continue from where you left off.";

const START: i64 = 1_800_000_000_000;
const RESETS: i64 = START + 600_000;
const DUE: i64 = RESETS + 30_000;

fn submit() -> ScriptStep {
    ScriptStep::Submit(Admission::Accepted)
}

fn limited(resets_at: Option<i64>) -> ScriptStep {
    ScriptStep::Emit(HarnessSignal::Event(HarnessEvent::UsageLimited {
        resets_at,
    }))
}

fn harness(resets_at: Option<i64>) -> ScriptedHarness {
    ScriptedHarness::new(vec![submit(), completed()]).then(vec![
        submit(),
        limited(resets_at),
        completed(),
        submit(),
        completed(),
    ])
}

async fn boot(harness: ScriptedHarness, clock: &ManualClock, wiring: Wiring) -> Engine {
    Engine::wired(Fixture::new().await, harness, clock.clock(), wiring).await
}

async fn limited_session(engine: &Engine) -> String {
    let id = engine.create("create").await;
    engine.send(&id, "first", "First").await.unwrap();
    engine
        .until(&id, "the limit", |value| {
            idle(value) && value.session.usage_limit.is_some()
        })
        .await;
    id
}

async fn update(engine: &Engine, command: &str, id: &str, params: serde_json::Value) {
    run::<SessionsUsageLimitUpdate>(engine, command, id, params)
        .await
        .unwrap();
}

async fn through_the_core(engine: &Engine) {
    engine.core().test_barrier().await.unwrap();
}

async fn freeze(engine: &Engine) {
    through_the_core(engine).await;
    tokio::time::pause();
}

async fn fire_at(engine: &Engine, clock: &ManualClock, now: i64) {
    clock.set_ms(now);
    tokio::time::sleep(RECHECK + Duration::from_millis(1)).await;
    through_the_core(engine).await;
}

fn users(value: &HostSession) -> Vec<String> {
    value
        .session
        .blocks
        .iter()
        .filter_map(|block| match &**block {
            Block::User(user) if !user.draft => Some(user.text.clone()),
            _ => None,
        })
        .collect()
}

async fn sent(engine: &Engine, id: &str) -> Vec<String> {
    users(&engine.fixture.find(id).await.unwrap())
}

fn submitted(engine: &Engine) -> Vec<String> {
    submits(&engine.harness.calls())
        .iter()
        .map(|input| input.text.clone())
        .collect()
}

async fn continued(engine: &Engine, id: &str) {
    let mut events = engine.events();
    let done = async || {
        let value = engine.fixture.find(id).await.unwrap();
        idle(&value) && submitted(engine).iter().any(|text| text == CONTINUE)
    };
    if done().await {
        return;
    }
    let revision = engine.fixture.find(id).await.unwrap().revision;
    super::saved_at(&mut events, id, revision, done).await;
}

#[tokio::test]
async fn a_reset_after_restart_needs_an_explicit_resume() {
    let clock = ManualClock::new(START);
    let engine = boot(harness(Some(RESETS)), &clock, Wiring::default()).await;
    let id = limited_session(&engine).await;
    let fixture = engine.stop().await;

    let harness = ScriptedHarness::new(vec![submit(), completed()]);
    let engine = Engine::wired(fixture, harness, clock.clock(), Wiring::default()).await;
    freeze(&engine).await;
    fire_at(&engine, &clock, DUE).await;
    assert_eq!(sent(&engine, &id).await, ["First"]);
    assert!(submitted(&engine).is_empty());
    assert_eq!(
        engine
            .fixture
            .find(&id)
            .await
            .unwrap()
            .session
            .usage_limit
            .unwrap()
            .resets_at,
        Some(RESETS)
    );

    engine.send(&id, "resume", CONTINUE).await.unwrap();
    continued(&engine, &id).await;
    engine.send(&id, "resume", CONTINUE).await.unwrap();
    fire_at(&engine, &clock, DUE + 60_000).await;
    assert_eq!(sent(&engine, &id).await, ["First", CONTINUE]);
    assert_eq!(submitted(&engine), [CONTINUE]);
    engine.stop().await;
}

#[tokio::test]
async fn dismissing_the_notice_does_not_send_a_turn() {
    let clock = ManualClock::new(START);
    let engine = boot(harness(None), &clock, Wiring::default()).await;
    let id = limited_session(&engine).await;
    assert_eq!(
        engine
            .fixture
            .find(&id)
            .await
            .unwrap()
            .session
            .usage_limit
            .unwrap()
            .resets_at,
        None
    );

    update(&engine, "dismiss", &id, json!({ "dismiss": true })).await;
    let value = engine.fixture.find(&id).await.unwrap();
    assert_eq!(value.session.usage_limit, None);
    assert_eq!(users(&value), ["First"]);
    assert_eq!(submitted(&engine), ["First"]);
    engine.stop().await;
}
