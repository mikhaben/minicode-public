use super::*;
use minicode_app_client::rules::agent_tree::AgentTreeRow;

fn idle(id: &str, created_at: i64) -> ChildAgent {
    let summary = json!({
        "id": id, "projectId": "p1", "app": "minicode", "harness": "claude", "title": format!("Agent {id}"),
        "cwd": "/tmp/p1", "status": "idle", "createdAt": created_at, "updatedAt": created_at, "revision": 1,
        "model": "claude:opus", "runtimeMode": "supervised", "parentSessionId": "s1",
    });
    let summary = serde_json::from_value(summary).expect("a child summary");
    ChildAgent {
        row: AgentTreeRow::of_summary(id.to_owned(), &summary),
    }
}

fn report_from(from: &str) -> Value {
    json!({ "version": 1, "kind": "outcome", "status": "settled", "from": from, "to": "s1", "body": format!("{from} finished the work") })
}

fn reports(froms: &[&str]) -> HostSession {
    let messages: Vec<Value> = froms.iter().map(|from| report_from(from)).collect();
    session(json!([
        { "role": "user", "id": "u1", "text": "Start", "startedAt": 1000 },
        { "role": "assistant", "id": "a1", "text": "Started" },
        { "role": "user", "id": "r1", "text": "report", "startedAt": 2000, "agentMessages": messages },
        { "role": "assistant", "id": "a2", "text": "Read the report" }
    ]))
}

#[gpui::test]
fn reports_whose_senders_all_have_rows_draw_nothing(cx: &mut TestAppContext) {
    let mut transcript = Transcript::default();
    transcript.sync(&reports(&["rowed"]));
    transcript.set_child_agents(vec![idle("rowed", 1500)]);
    let (_, cx) = mount_host(transcript, cx);
    assert!(cx.debug_bounds("user:r1-report-0").is_none());
    assert!(cx.debug_bounds("bubble-user:r1").is_none());
    cx.debug_bounds("reply-a2")
        .expect("the reply to the reports keeps its own run");
}
