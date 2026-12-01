use super::*;
use serde_json::json;
use std::cell::Cell;

thread_local! {
    static PREPARED: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn prepared() {
    PREPARED.with(|count| count.set(count.get() + 1));
}

fn block(value: serde_json::Value) -> Arc<Block> {
    Arc::new(serde_json::from_value(value).expect("synthetic turn block"))
}

fn session() -> Session {
    serde_json::from_value(json!({
        "id": "s", "cwd": "/w", "harness": "claude", "model": "m",
        "modelSettings": {}, "title": "Test", "runtimeMode": "supervised", "busy": true
    }))
    .expect("synthetic grouping session")
}

fn history() -> Vec<Arc<Block>> {
    (0..100)
        .flat_map(|index| {
            [
                block(
                    json!({"id": format!("u{index}"), "role": "user", "text": "Ask",
                    "turn": {"runId": format!("r{index}"), "state": "settled"}}),
                ),
                block(json!({"id": format!("a{index}"), "role": "assistant", "text": "Answer"})),
            ]
        })
        .collect()
}

#[test]
fn streaming_reprepares_only_the_affected_group_without_losing_copy_or_requests() {
    let mut blocks = history();
    let session = session();
    let previous = group_turns(&blocks, &session, None);
    blocks[199] = block(json!({"id": "a99", "role": "assistant", "text": "Answer appended"}));
    blocks.push(block(
        json!({"id": "approval", "role": "approval", "text": "Allow?",
        "requestId": "approve"}),
    ));
    PREPARED.with(|count| count.set(0));
    let next = group_turns(&blocks, &session, Some(&previous));
    assert_eq!(
        next.list.as_ref(),
        group_turns(&blocks, &session, None).list.as_ref()
    );
    let Turn::Agent(last) = next.list.last().expect("last grouped reply") else {
        panic!("reply")
    };
    assert_eq!(last.copy_text, "Answer appended");
    assert!(
        matches!(&last.request, Some(TurnRequest::Approval(request)) if request.request_id.0 == "approve")
    );
    for (old, new) in previous.list.iter().zip(next.list.iter()).take(198) {
        assert!(old.same(new));
    }
}

#[test]
fn a_tail_append_does_not_rebuild_hidden_groups() {
    let mut blocks = history();
    let session = session();
    let previous = group_turns(&blocks, &session, None);
    blocks[199] = block(json!({"id": "a99", "role": "assistant", "text": "Answer appended"}));
    PREPARED.with(|count| count.set(0));
    let _ = group_turns(&blocks, &session, Some(&previous));
    PREPARED.with(|count| assert_eq!(count.get(), 1));
}

#[test]
fn edits_reorders_steers_removals_and_context_changes_match_a_fresh_projection() {
    let mut blocks = history();
    let mut session = session();
    let mut previous = group_turns(&blocks, &session, None);
    for step in 0..8 {
        match step {
            0 => blocks[1] = block(json!({"id":"a0", "role":"assistant", "text":"Edited"})),
            1 => blocks.swap(4, 6),
            2 => blocks.insert(
                3,
                block(json!({"id":"steer", "role":"user", "text":"Smaller"})),
            ),
            3 => blocks.truncate(40),
            4 => blocks.push(block(json!({"id":"next", "role":"user", "text":"Next",
                "turn":{"runId":"next", "state":"running"}}))),
            5 => {
                session.model = "new-model".into();
                session.cwd = "/other".into();
            }
            6 => {
                session.busy = false;
                blocks.clear();
            }
            _ => blocks = history(),
        }
        let next = group_turns(&blocks, &session, Some(&previous));
        let changes = next.changes_since(Some(&previous));
        let mut reconstructed = previous.list.as_ref().clone();
        reconstructed.splice(changes.old, next.list[changes.new].iter().cloned());
        assert_eq!(reconstructed, *next.list, "changed interval at step {step}");
        assert_eq!(
            next.list.as_ref(),
            group_turns(&blocks, &session, None).list.as_ref(),
            "step {step}"
        );
        previous = next;
    }
}

#[test]
fn changed_turn_intervals_exclude_the_unchanged_history_and_include_local_prompts() {
    let mut blocks = history();
    let session = session();
    let previous = group_turns(&blocks, &session, None);
    assert_eq!(
        previous.changes_since(None),
        TurnChanges {
            old: 0..0,
            new: 0..200
        }
    );
    assert_eq!(
        previous.changes_since(Some(&previous)),
        TurnChanges {
            old: 200..200,
            new: 200..200
        }
    );
    blocks[199] = block(json!({"id":"a99","role":"assistant","text":"More"}));
    let next = group_turns(&blocks, &session, Some(&previous));
    assert_eq!(
        next.changes_since(Some(&previous)),
        TurnChanges {
            old: 199..200,
            new: 199..200
        }
    );
    let prompt = Arc::new(sent_turn("local", "Local", Vec::new(), None));
    let overlaid = next
        .clone()
        .with_sent_prompts(&[prompt], &Default::default());
    assert_eq!(
        overlaid.changes_since(Some(&next)),
        TurnChanges {
            old: 200..200,
            new: 200..201
        }
    );
    assert_eq!(
        next.changes_since(Some(&overlaid)),
        TurnChanges {
            old: 200..201,
            new: 200..200
        }
    );
}
