use super::*;

fn conn(sessions: &[(&str, &str)], creations: &[(&str, &str, Option<&str>)]) -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(minicode_sessions::SCHEMA).unwrap();
    conn.execute_batch(include_str!("../schema.sql")).unwrap();
    conn.pragma_update(None, "foreign_keys", false).unwrap();
    for (id, mode) in sessions {
        conn.execute(
            "INSERT INTO sessions (id, project_id, app, status, revision, created_at, \
                 updated_at, title, harness, archived, has_user_message, needs_input, \
                 body) VALUES (?1, 'p', 'minicode', 'idle', 1, 0, 0, '', 'claude', 0, 0, 0, ?2)",
            params![id, serde_json::json!({ "agentMode": mode }).to_string()],
        )
        .unwrap();
    }
    for (id, kind, parent) in creations {
        conn.execute(
            "INSERT INTO agent_creations (session_id, creator_id, creator_harness, \
                 parent_id, kind, depth, may_orchestrate, reports_at_creation) \
                 VALUES (?1, 'creator', 'claude', ?2, ?3, 1, 0, 1)",
            params![id, parent, kind],
        )
        .unwrap();
    }
    conn
}

#[test]
fn background_work_keeps_a_session_working_or_background() {
    let conn = conn(&[("child", "off")], &[]);
    let value = |tasks: &[&str], agents: u32| -> HostSession {
        serde_json::from_value(serde_json::json!({
                "projectId": "p", "app": "minicode", "revision": 1, "status": "idle", "createdAt": 0, "updatedAt": 0,
                "session": {"id": "child", "harness": "claude", "model": "claude:sonnet-5",
                    "modelSettings": {}, "runtimeMode": "supervised", "title": "", "cwd": "/repo",
                    "backgroundTasks": tasks, "backgroundAgents": agents},
            }))
            .unwrap()
    };
    let store = AgentStore::new(&conn);
    let state = |tasks: &[&str], agents| store.work_state(&value(tasks, agents), false).unwrap();
    assert_eq!(state(&["Review the change", "pnpm dev"], 1), "working");
    assert_eq!(state(&["pnpm dev"], 0), "background");
    assert_eq!(state(&[], 0), "idle");
}

#[test]
fn only_a_waking_report_in_the_queue_holds_the_subtree() {
    let conn = conn(&[("parent", "off")], &[]);
    let queued = |policy: Option<&str>| {
        let mut message = serde_json::json!({"version": 1, "kind": "notice",
                "from": "child", "to": "parent", "deliveryId": "child:notice:m:message:parent",
                "body": "The user messaged it."});
        if let Some(policy) = policy {
            message["policy"] = serde_json::json!(policy);
        }
        let body = serde_json::json!({"session": {"queuedMessages": [{"id": "q1",
                "text": "notice", "attachments": [], "agentMessages": [message]}]}});
        conn.execute(
            "UPDATE sessions SET body = ?1 WHERE id = 'parent'",
            [body.to_string()],
        )
        .unwrap();
        AgentStore::new(&conn).subtree_settled("parent").unwrap()
    };
    assert!(queued(Some("passive")));
    assert!(!queued(None));
    assert!(!queued(Some("wake")));
}

#[test]
fn a_held_message_keeps_a_session_working_until_it_is_refused() {
    let conn = conn(&[("child", "off")], &[]);
    let value = |sending: serde_json::Value| -> HostSession {
        serde_json::from_value(serde_json::json!({
                "projectId": "p", "app": "minicode", "revision": 1, "status": "idle", "createdAt": 0, "updatedAt": 0,
                "session": {"id": "child", "harness": "claude", "model": "claude:sonnet-5",
                    "modelSettings": {}, "runtimeMode": "supervised", "title": "", "cwd": "/repo",
                    "sending": [sending]},
            }))
            .unwrap()
    };
    let held = serde_json::json!({"id": "m1", "method": "send", "text": "Ship it", "until": 0});
    let mut refused = held.clone();
    refused["refused"] = serde_json::json!({"code": "busy", "message": "Session is busy",
            "retryable": false, "uncertain": false});
    let store = AgentStore::new(&conn);
    assert_eq!(store.work_state(&value(held), false).unwrap(), "working");
    assert_eq!(store.work_state(&value(refused), false).unwrap(), "idle");
}

fn turn(state: &str, blocks: serde_json::Value) -> HostSession {
    serde_json::from_value(serde_json::json!({
            "projectId": "p", "app": "minicode", "revision": 1, "status": state, "createdAt": 0, "updatedAt": 0,
            "session": {"id": "child", "harness": "claude", "model": "claude:sonnet-5",
                "modelSettings": {}, "runtimeMode": "supervised", "title": "", "cwd": "/repo",
                "blocks": blocks},
        }))
        .unwrap()
}

fn said(id: &str, text: &str) -> serde_json::Value {
    serde_json::json!({"role": "assistant", "id": id, "text": text})
}

fn tool(id: &str) -> serde_json::Value {
    serde_json::json!({"role": "tool", "id": id, "title": "Read src/app.ts"})
}

fn outcome(blocks: &[serde_json::Value], state: TurnState) -> AgentMessage {
    let mut all = vec![serde_json::json!({"role": "user", "id": "u", "text": "Fix it"})];
    all.extend_from_slice(blocks);
    outcome_message(&turn("idle", serde_json::Value::Array(all)), "u", state).message
}

#[test]
fn an_outcome_is_the_final_reply() {
    let first = outcome(
        &[
            said("a1", "Reading…"),
            tool("t1"),
            said("a2", "Now the fix"),
            tool("t2"),
            said("a3", "DONE: x"),
        ],
        TurnState::Settled,
    );
    assert_eq!(first.body, "DONE: x");
    assert!(!first.truncated);
    let joined = outcome(
        &[
            said("a1", "A"),
            tool("t1"),
            said("a2", "B"),
            said("a3", "C"),
        ],
        TurnState::Settled,
    );
    assert_eq!(joined.body, "B\n\nC");
    let last = outcome(
        &[said("a1", "A"), said("a2", "B"), tool("t1")],
        TurnState::Settled,
    );
    assert_eq!(last.body, "B");
    let failed = outcome(
        &[
            said("a1", "Reading…"),
            tool("t1"),
            said("a2", "Half done"),
            serde_json::json!({"role": "system", "id": "s", "text": "Claude exited"}),
        ],
        TurnState::Failed,
    );
    assert_eq!(failed.body, "Claude exited\n\nHalf done");
}

#[test]
fn a_final_reply_past_the_limit_is_cut_with_a_note() {
    let long = "x".repeat(20_000);
    let cut = outcome(&[said("a", &long)], TurnState::Settled);
    assert!(cut.truncated);
    assert_eq!(
        cut.body,
        format!(
            "{}\n\n[cut: outcome_chars=16000, the reply has 20000; write long reports with \
                 minicode-cli artifacts write and name the id]",
            "x".repeat(16_000)
        )
    );
    let exact = outcome(&[said("a", &"y".repeat(16_000))], TurnState::Settled);
    assert!(!exact.truncated);
    assert_eq!(exact.body.chars().count(), 16_000);
}

fn record(run: &str, state: &str, provenance: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"runId": run, "state": state, "provenance": provenance})
}

fn task_provenance() -> serde_json::Value {
    serde_json::json!({"initiatedBy": {"kind": "agent", "sessionId": "parent"},
            "exchangeId": "u1", "task": {"senderSessionId": "parent", "requestId": "task-1",
                "generation": 1, "exchangeId": "parent-turn"}})
}

fn user_provenance(exchange: &str) -> serde_json::Value {
    serde_json::json!({"initiatedBy": {"kind": "user"}, "exchangeId": exchange})
}

fn child_turns(state: &str, more: &[serde_json::Value]) -> HostSession {
    let mut blocks = vec![
        serde_json::json!({"role": "user", "id": "u1", "text": "<minicode kind=\"task\">",
                "startedAt": 1, "turn": record("r1", "settled", task_provenance()),
                "agentMessages": [{"version": 1, "kind": "task", "from": "parent",
                    "to": "child", "generation": 1, "requestId": "task-1",
                    "body": "Fix it"}]}),
        said("a1", "Task done"),
        serde_json::json!({"role": "user", "id": "u2", "text": "Look at the edge case too",
                "startedAt": 2, "turn": record("r2", state, user_provenance("u2"))}),
        said("a2", "Looked at it"),
    ];
    blocks.extend_from_slice(more);
    serde_json::from_value(serde_json::json!({
            "projectId": "p", "app": "minicode", "revision": 1, "status": "idle", "createdAt": 0, "updatedAt": 0,
            "session": {"id": "child", "harness": "claude", "model": "claude:sonnet-5",
                "modelSettings": {}, "runtimeMode": "supervised", "title": "", "cwd": "/repo",
                "parentSessionId": "parent", "blocks": blocks},
        }))
        .unwrap()
}

fn child_with_user_turn(state: &str) -> HostSession {
    child_turns(state, &[])
}

#[test]
fn a_user_turns_outcome_answers_no_task() {
    let value = child_with_user_turn("settled");
    let user = outcome_message(&value, "u2", TurnState::Settled).addressed("parent");
    assert_eq!((user.generation, user.request_id.as_deref()), (None, None));
    assert_eq!(user.origin, Some(Actor::user()));
    assert_eq!(
        user.body,
        "Session child finished a turn the user started there. This is the user's exchange \
             with it, not the result of a task of yours.\n\nLooked at it"
    );
    let mut before = value.clone();
    before.session.blocks.truncate(2);
    let task = outcome_message(&before, "u1", TurnState::Settled);
    let parent = task.addressed("parent");
    assert_eq!(
        (
            parent.generation,
            parent.request_id.as_deref(),
            parent.exchange_id.as_deref(),
            parent.body.as_str()
        ),
        (Some(1), Some("task-1"), Some("parent-turn"), "Task done")
    );
    let operator = task.addressed("operator");
    assert_eq!(operator.request_id, None);
    assert_eq!(
        operator.body,
        "This turn worked on task task-1 from session parent.\n\nTask done"
    );
}

#[test]
fn a_user_turns_attention_answers_no_task() {
    let value = child_with_user_turn("running");
    let pending = PendingInteraction {
        kind: InteractionKind::Approval,
        request_id: minicode_protocol::sessions::RequestId("q".to_owned()),
        label: "Bash".to_owned(),
        detail: "rm -rf build".to_owned(),
    };
    let message = attention_message(&value, "r2:q", &pending).addressed("parent");
    assert_eq!(
        (message.generation, message.request_id.as_deref()),
        (None, None)
    );
    assert!(message.body.starts_with(
        "This waits in a turn the user started in session child, not on a task of yours."
    ));
}

#[test]
fn an_archive_ends_its_watches_and_keeps_only_the_users_notice() {
    let conn = watched_child("a1", "failed");
    conn.execute_batch(
        "INSERT INTO sessions (id, project_id, status, revision, created_at, updated_at, \
             title, harness, archived, has_user_message, needs_input, body, app) \
             SELECT 'watched', project_id, status, revision, created_at, updated_at, title, \
             harness, archived, has_user_message, needs_input, body, app \
             FROM sessions WHERE id = 'child'; \
             INSERT INTO agent_watches (watcher_id, session_id, creation, revision) \
             VALUES ('parent', 'watched', 0, 1), ('child', 'watched', 0, 1);",
    )
    .unwrap();
    let mut store = AgentStore::new(&conn);
    assert_eq!(store.failed_turns(None).unwrap(), ["child"]);
    for (delivery, kind) in [("outcome", "outcome"), ("notice", "notice")] {
        conn.execute(
            "INSERT INTO agent_batches (delivery_id, watcher_id, target_id, kind, state, \
                 messages, policy, route) \
                 VALUES (?1, 'parent', 'child', ?2, 'pending', '[]', 'passive', 'watch')",
            [delivery, kind],
        )
        .unwrap();
    }

    conn.execute("UPDATE sessions SET archived = 1 WHERE id = 'child'", [])
        .unwrap();
    store.archive_changed("child", true).unwrap();
    let listed: Vec<String> = store
        .watching("parent")
        .unwrap()
        .into_iter()
        .map(|entry| entry.session_id)
        .collect();
    assert_eq!(listed, ["watched"]);
    assert_eq!(store.failed_turns(None).unwrap(), Vec::<String>::new());
    assert!(store.watches_of("child").unwrap().is_empty());
    assert!(store.watched_by("child").unwrap().is_empty());
    let left: Vec<String> = conn
        .prepare("SELECT delivery_id FROM agent_batches WHERE target_id = 'child'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(left, ["notice"]);
}

#[test]
fn coming_back_restores_only_the_parents_watch() {
    let conn = watched_child("a1", "settled");
    conn.execute_batch(
        "INSERT INTO agent_watches (watcher_id, session_id, creation, revision) \
             VALUES ('operator', 'child', 0, 1);",
    )
    .unwrap();
    let mut store = AgentStore::new(&conn);
    conn.execute("UPDATE sessions SET archived = 1 WHERE id = 'child'", [])
        .unwrap();
    store.archive_changed("child", true).unwrap();
    assert!(store.subtree_settled("parent").unwrap());

    conn.execute("UPDATE sessions SET archived = 0 WHERE id = 'child'", [])
        .unwrap();
    store.archive_changed("child", false).unwrap();
    let watches = store.watches_of("child").unwrap();
    assert_eq!(watches.len(), 1, "{watches:?}");
    assert_eq!(watches[0].watcher_id, "parent");
    assert_eq!(watches[0].skip_anchor.as_deref(), Some("a1"));
    assert!(store.subtree_settled("parent").unwrap());
}

fn watched_child(anchor: &str, state: &str) -> Connection {
    let conn = conn(
        &[("parent", "orchestrate"), ("child", "off")],
        &[("child", "attached", Some("parent"))],
    );
    conn.execute(
        "UPDATE sessions SET turn_block_id = ?1, turn_run_id = 'r', turn_state = ?2 \
             WHERE id = 'child'",
        params![anchor, state],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO agent_watches (watcher_id, session_id, creation, revision) \
             VALUES ('parent', 'child', 1, 1)",
        [],
    )
    .unwrap();
    conn
}

fn batch(conn: &Connection, anchor: &str, state: &str, wake: bool) {
    let message = serde_json::json!([{"version": 1, "kind": "outcome", "from": "child",
            "to": "parent", "requestId": "task-1", "body": "Task done"}]);
    conn.execute(
        "INSERT INTO agent_batches (delivery_id, watcher_id, target_id, anchor_id, kind, \
             messages, state, wake, policy, route) \
             VALUES (?1, 'parent', 'child', ?2, 'outcome', ?3, ?4, ?5, 'wake', 'watch')",
        params![
            format!("child:{anchor}:outcome:parent"),
            anchor,
            message.to_string(),
            state,
            wake
        ],
    )
    .unwrap();
}

fn batch_row(conn: &Connection, anchor: &str) -> (String, bool, Vec<AgentMessage>) {
    let (state, wake, messages): (String, Option<bool>, String) = conn
        .query_row(
            "SELECT state, wake, messages FROM agent_batches WHERE anchor_id = ?1 \
                 AND kind = 'outcome'",
            [anchor],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    (
        state,
        wake.unwrap_or(false),
        serde_json::from_str(&messages).unwrap(),
    )
}

fn batch_state(conn: &Connection, anchor: &str) -> String {
    batch_row(conn, anchor).0
}

fn started(conn: &Connection, saved: &HostSession, previous: &str, anchor: &str) {
    conn.execute(
        "UPDATE sessions SET turn_block_id = ?1, turn_state = 'running' WHERE id = 'child'",
        [anchor],
    )
    .unwrap();
    let turn = LatestTurn {
        anchor: anchor.to_owned(),
        state: TurnState::Running,
    };
    AgentStore::new(conn)
        .on_session_saved(saved, Some(previous), Some(&turn), false)
        .unwrap();
}

#[test]
fn a_user_turn_releases_the_held_task_outcome_as_interim() {
    let conn = watched_child("u1", "settled");
    batch(&conn, "u1", "held", true);
    started(&conn, &child_with_user_turn("running"), "u1", "u2");
    let (state, wake, messages) = batch_row(&conn, "u1");
    assert_eq!((state.as_str(), wake), ("pending", false));
    let released = messages.last().unwrap();
    assert!(released.interim);
    assert!(
        released.body.starts_with(
            "Interim result from session child for your task task-1: the user started a \
                 separate turn in it before this result was delivered."
        ),
        "{}",
        released.body
    );
    assert!(released.body.ends_with("Task done"));
}

#[test]
fn an_interim_result_names_who_started_the_displacing_turn() {
    for (initiator, said) in [
        (
            serde_json::json!({"kind": "agent", "sessionId": "other"}),
            "session other started a separate turn in it",
        ),
        (
            serde_json::json!({"kind": "automation", "automationId": "nightly"}),
            "automation nightly started a separate turn in it",
        ),
        (
            serde_json::json!({"kind": "daemon"}),
            "Minicode started a separate turn in it",
        ),
    ] {
        let displacing = serde_json::json!({"role": "user", "id": "u3", "text": "Next",
                "startedAt": 3, "turn": record("r3", "running",
                    serde_json::json!({"initiatedBy": initiator, "exchangeId": "u3"}))});
        let conn = watched_child("u2", "settled");
        batch(&conn, "u1", "held", true);
        started(&conn, &child_turns("settled", &[displacing]), "u2", "u3");
        let (state, _, messages) = batch_row(&conn, "u1");
        assert_eq!(state, "pending");
        let body = &messages.last().unwrap().body;
        assert!(
            body.starts_with(&format!(
                "Interim result from session child for your task task-1: {said} before \
                     this result was delivered."
            )),
            "{body}"
        );
    }
}

#[test]
fn a_newer_turn_leaves_the_pending_task_outcome_on_reevaluation() {
    let conn = watched_child("u2", "running");
    batch(&conn, "u1", "pending", false);
    AgentStore::new(&conn).reevaluate().unwrap();
    assert_eq!(batch_state(&conn, "u1"), "pending");
}

#[test]
fn only_a_continuation_supersedes_and_only_its_own_exchange() {
    let wake = |exchange: serde_json::Value| {
        vec![
            serde_json::json!({"role": "user", "id": "u3", "text": "", "startedAt": 3,
                "wake": {"reason": "background"},
                "turn": record("r3", "running", exchange)}),
        ]
    };
    let continued = serde_json::json!({"initiatedBy": {"kind": "daemon"},
            "exchangeId": "u1", "task": task_provenance()["task"]});
    let conn = watched_child("u2", "settled");
    batch(&conn, "u1", "held", true);
    batch(&conn, "u2", "held", true);
    started(&conn, &child_turns("settled", &wake(continued)), "u2", "u3");
    assert_eq!(batch_state(&conn, "u1"), "superseded");
    let (state, _, messages) = batch_row(&conn, "u2");
    assert_eq!(state, "pending");
    assert!(messages.last().unwrap().interim);

    let conn = watched_child("u2", "settled");
    batch(&conn, "u1", "held", true);
    batch(&conn, "u2", "held", true);
    let unknown = serde_json::json!({"initiatedBy": {"kind": "daemon"}, "exchangeId": "u3"});
    started(&conn, &child_turns("settled", &wake(unknown)), "u2", "u3");
    assert_eq!(batch_state(&conn, "u1"), "pending");
    assert_eq!(batch_state(&conn, "u2"), "pending");
}

fn setting(kind: SettingKind, key: Option<&str>, from: &str, to: &str) -> SettingChange {
    SettingChange {
        kind,
        key: key.map(str::to_owned),
        from: Some(from.to_owned()),
        to: Some(to.to_owned()),
    }
}

fn configured(conn: &Connection, operation: &str, changes: Vec<SettingChange>, boundary: &str) {
    let fact = ActionFact {
        subject: "child".to_owned(),
        actor: Actor::user(),
        operation: operation.to_owned(),
        action: ActionDetail::Configure {
            changes,
            boundary: Some(boundary.to_owned()),
        },
    };
    AgentStore::new(conn).action_committed(&fact).unwrap();
}

fn waiting_changes(conn: &Connection) -> Vec<(Option<String>, Option<String>)> {
    AgentStore::new(conn)
        .batches(&[BatchState::Pending])
        .unwrap()
        .into_iter()
        .filter_map(|batch| batch.report()?.change.clone())
        .map(|change| (change.from, change.to))
        .collect()
}

#[test]
fn a_settings_notice_is_the_net_change_until_the_next_turn() {
    let conn = watched_child("u1", "settled");
    let model = |from, to| setting(SettingKind::Model, None, from, to);
    let effort = |from, to| setting(SettingKind::ModelSetting, Some("effort"), from, to);
    configured(
        &conn,
        "c1",
        vec![model("a", "b"), effort("low", "high")],
        "u1",
    );
    configured(&conn, "c2", vec![model("b", "c")], "u1");
    assert_eq!(
        waiting_changes(&conn),
        [
            (Some("low".into()), Some("high".into())),
            (Some("a".into()), Some("c".into()))
        ]
    );
    configured(&conn, "c3", vec![model("c", "a")], "u1");
    assert_eq!(
        waiting_changes(&conn),
        [(Some("low".into()), Some("high".into()))],
        "the change back is withdrawn, the other setting's stays"
    );
    let taken: Vec<String> = AgentStore::new(&conn)
        .batches(&[BatchState::Pending])
        .unwrap()
        .into_iter()
        .map(|batch| batch.delivery_id)
        .collect();
    AgentStore::new(&conn).claim("parent", &taken).unwrap();
    configured(&conn, "c4", vec![effort("high", "low")], "u1");
    assert_eq!(
        waiting_changes(&conn),
        [(Some("high".into()), Some("low".into()))]
    );
    configured(&conn, "c5", vec![effort("low", "high")], "u2");
    assert_eq!(
        waiting_changes(&conn),
        [
            (Some("high".into()), Some("low".into())),
            (Some("low".into()), Some("high".into()))
        ]
    );
    configured(&conn, "c5", vec![effort("low", "high")], "u2");
    assert_eq!(
        waiting_changes(&conn).len(),
        2,
        "a retry told the parent twice"
    );
}

#[test]
fn a_deletion_leaves_each_surviving_watcher_a_tombstone_and_its_history() {
    let conn = conn(
        &[
            ("parent", "orchestrate"),
            ("child", "orchestrate"),
            ("grandchild", "off"),
        ],
        &[
            ("child", "attached", Some("parent")),
            ("grandchild", "attached", Some("child")),
        ],
    );
    conn.execute_batch(
        "UPDATE sessions SET title = 'Builder', created_at = 42, harness = 'codex'
             WHERE id = 'child';
             INSERT INTO session_attributes VALUES
                 ('child', 'module:agents', 'mascot', 'string', 'frog');
             INSERT INTO agent_watches (watcher_id, session_id, creation, revision)
             VALUES ('parent', 'child', 1, 1), ('child', 'grandchild', 1, 1);",
    )
    .unwrap();
    batch(&conn, "u1", "held", false);
    conn.execute(
        "INSERT INTO agent_batches (delivery_id, watcher_id, target_id, kind, messages, state, \
             policy, route) VALUES ('ask', 'parent', 'child', 'attention', '[]', 'pending', \
             'wake', 'watch')",
        [],
    )
    .unwrap();
    let members = ["child".to_owned(), "grandchild".to_owned()];
    let deletion = Deletion {
        operation: "delete-1".to_owned(),
        actor: Actor::user(),
    };
    AgentStore::new(&conn)
        .deleting(&members, &deletion)
        .unwrap();
    let groups: Vec<Batch> = AgentStore::new(&conn)
        .batches(&[BatchState::Pending])
        .unwrap();
    let [group] = &groups[..] else {
        panic!("{groups:?}")
    };
    assert_eq!(
        (
            group.watcher_id.as_str(),
            group.route,
            group.passive,
            group.kind
        ),
        ("parent", Route::Deleted, true, BatchKind::Notice)
    );
    let [tombstone, history] = &group.messages[..] else {
        panic!("{:?}", group.messages)
    };
    assert_eq!(
        (tombstone.action, tombstone.affected),
        (Some(AgentAction::Delete), Some(1))
    );
    assert!(history.historical && history.request_id.as_deref() == Some("task-1"));
    assert!(history.body.ends_with("Task done"));
    assert_eq!(batch_state(&conn, "u1"), "superseded");
    let attentions: i64 = conn
        .query_row(
            "SELECT count(*) FROM agent_batches WHERE kind = 'attention'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(attentions, 0);
    conn.execute_batch(
        "DELETE FROM agent_watches WHERE session_id IN ('child', 'grandchild') \
                 OR watcher_id IN ('child', 'grandchild');
             DELETE FROM agent_creations WHERE session_id IN ('child', 'grandchild');
             DELETE FROM sessions WHERE id IN ('child', 'grandchild');",
    )
    .unwrap();
    assert!(AgentStore::new(&conn).routes(group).unwrap());
    let listed = AgentStore::new(&conn).watching("parent").unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|entry| (
                entry.session_id.as_str(),
                entry.relation,
                entry.tombstone.as_ref().map(|tomb| (
                    tomb.title.as_str(),
                    tomb.affected,
                    tomb.created_at,
                    tomb.mascot.as_deref(),
                    tomb.harness
                ))
            ))
            .collect::<Vec<_>>(),
        [(
            "child",
            WatchRelation::Child,
            Some((
                "Builder",
                1,
                Some(42),
                Some("frog"),
                Some(HarnessId::new("codex"))
            ))
        )]
    );
}

#[test]
fn a_non_string_mascot_is_ignored_on_delete() {
    let tombstone_mascot = |seed: &str| {
        let conn = conn(
            &[("parent", "orchestrate"), ("child", "orchestrate")],
            &[("child", "attached", Some("parent"))],
        );
        conn.execute_batch(&format!(
            "INSERT INTO agent_watches (watcher_id, session_id, creation, revision)
                 VALUES ('parent', 'child', 1, 1);
                 {seed}"
        ))
        .unwrap();
        let deletion = Deletion {
            operation: "delete-1".to_owned(),
            actor: Actor::user(),
        };
        AgentStore::new(&conn)
            .deleting(&["child".to_owned()], &deletion)
            .unwrap();
        conn.query_row(
            "SELECT mascot FROM agent_subject_history WHERE subject_id = 'child'",
            [],
            |row| row.get::<_, Option<String>>(0),
        )
        .unwrap()
    };
    assert_eq!(
        tombstone_mascot(
            "INSERT INTO session_attributes VALUES ('child', 'app:minicode', 'mascot', 'bool', 1);"
        ),
        None
    );
    assert_eq!(
        tombstone_mascot(
            "INSERT INTO session_attributes VALUES
                     ('child', 'app:minicode', 'mascot', 'string', 'owl'),
                     ('child', 'module:agents', 'mascot', 'string', 'frog');"
        )
        .as_deref(),
        Some("owl")
    );
}
