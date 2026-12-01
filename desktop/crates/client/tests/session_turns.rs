use std::sync::Arc;

use minicode_app_client::rules::session_turns::{Turn, Turns, group_turns};
use minicode_protocol::sessions::{Block, Session};
use serde_json::json;

fn block(value: serde_json::Value) -> Arc<Block> {
    Arc::new(serde_json::from_value(value).expect("a block"))
}

fn session(busy: bool) -> Session {
    serde_json::from_value(json!({
        "id": "s", "cwd": "/w", "harness": "claude", "model": "claude:opus-5-5",
        "modelSettings": {}, "runtimeMode": "supervised", "title": "T", "busy": busy,
    }))
    .expect("a session")
}

fn same(a: &Turn, b: &Turn) -> bool {
    match (a, b) {
        (Turn::User(a), Turn::User(b)) => Arc::ptr_eq(a, b),
        (Turn::Agent(a), Turn::Agent(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

fn ids(turns: &Turns) -> Vec<&str> {
    turns.list().iter().map(Turn::id).collect()
}

mod session_turns {
    use super::*;

    #[test]
    fn an_unchanged_transcript_keeps_its_turn_list() {
        let blocks = vec![
            block(
                json!({ "id": "u1", "role": "user", "text": "One", "turn": { "runId": "r1", "state": "settled" } }),
            ),
            block(json!({ "id": "a1", "role": "assistant", "text": "Done one." })),
        ];
        let turns = group_turns(&blocks, &session(false), None);
        let again = group_turns(&blocks.clone(), &session(false), Some(&turns));
        assert!(Arc::ptr_eq(turns.list(), again.list()));
    }

    #[test]
    fn an_append_replaces_only_the_turn_it_touches() {
        let mut blocks = vec![
            block(
                json!({ "id": "u1", "role": "user", "text": "One", "turn": { "runId": "r1", "state": "settled" } }),
            ),
            block(json!({ "id": "a1", "role": "assistant", "text": "Done one." })),
            block(
                json!({ "id": "u2", "role": "user", "text": "Two", "turn": { "runId": "r2", "state": "running" } }),
            ),
            block(json!({ "id": "a2", "role": "assistant", "text": "Working", "streaming": true })),
        ];
        let turns = group_turns(&blocks, &session(true), None);
        blocks[3] = block(
            json!({ "id": "a2", "role": "assistant", "text": "Working on it", "streaming": true }),
        );
        let next = group_turns(&blocks, &session(true), Some(&turns));
        assert!(!Arc::ptr_eq(turns.list(), next.list()));
        assert_eq!(ids(&next), ["user:u1", "agent:u1", "user:u2", "agent:u2"]);
        for index in 0..3 {
            assert!(
                same(&turns.list()[index], &next.list()[index]),
                "turn {index}"
            );
        }
        assert!(!same(&turns.list()[3], &next.list()[3]));
        let settled = group_turns(&blocks, &session(false), Some(&next));
        assert!(same(&settled.list()[0], &next.list()[0]));
        assert!(!same(&settled.list()[3], &next.list()[3]));
    }

    #[test]
    fn a_steer_keeps_the_segments_it_did_not_touch() {
        let mut blocks = vec![
            block(
                json!({ "id": "ask", "role": "user", "text": "Build it", "turn": { "runId": "r", "state": "running" } }),
            ),
            block(json!({ "id": "a1", "role": "assistant", "text": "Starting." })),
            block(json!({ "id": "steer", "role": "user", "text": "Smaller" })),
            block(
                json!({ "id": "a2", "role": "assistant", "text": "Switching", "streaming": true }),
            ),
        ];
        let turns = group_turns(&blocks, &session(true), None);
        assert_eq!(
            ids(&turns),
            ["user:ask", "agent:ask", "user:steer", "agent:steer"]
        );
        let again = group_turns(&blocks, &session(true), Some(&turns));
        assert!(Arc::ptr_eq(turns.list(), again.list()));
        blocks[3] = block(
            json!({ "id": "a2", "role": "assistant", "text": "Switching now", "streaming": true }),
        );
        let next = group_turns(&blocks, &session(true), Some(&turns));
        assert!(same(&turns.list()[0], &next.list()[0]));
        assert!(same(&turns.list()[2], &next.list()[2]));
        assert!(!same(&turns.list()[3], &next.list()[3]));
    }
}
