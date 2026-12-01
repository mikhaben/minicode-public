use super::*;

#[test]
fn working_children_do_not_turn_an_old_finished_turn_into_a_blue_unread_badge() {
    let list = world(
        vec![summary(
            "s",
            20,
            json!({
                "latestTurn":{"runId":"r","state":"settled"}, "runningSubagents":1, "seenAt":0
            }),
        )],
        &[],
        &[],
        &[],
    );
    let shown = shown_at(&list, NavigatorBucket::All, None, 100);
    let card = shown
        .sections
        .iter()
        .flat_map(|section| &section.cards)
        .find(|card| card.id == "s")
        .expect("parent session");
    assert!(matches!(
        card.indicator.kind,
        minicode_app_client::rules::session_list::RowIndicatorKind::Working
            | minicode_app_client::rules::session_list::RowIndicatorKind::Background
    ));
    assert_eq!(card.unread_at, None);
}

#[test]
fn read_questions_and_errors_stop_contributing_to_the_project_unread_count() {
    for (seen, unread) in [(0, Some(20)), (20, None), (30, None)] {
        for details in [
            json!({"needsInput":true, "seenAt":seen}),
            json!({"latestTurn":{"runId":"r","state":"failed"}, "seenAt":seen}),
            json!({"latestTurn":{"runId":"r","state":"settled"}, "seenAt":seen}),
        ] {
            let list = world(vec![summary("s", 20, details)], &[], &[], &[]);
            let shown = shown_at(&list, NavigatorBucket::All, None, 100);
            let card = shown
                .sections
                .iter()
                .flat_map(|section| &section.cards)
                .find(|card| card.id == "s")
                .expect("session card");
            assert_eq!(
                card.unread_at, unread,
                "seenAt={seen}, kind={:?}",
                card.indicator.kind
            );
            let active = shown_at(&list, NavigatorBucket::All, Some("s"), 100);
            assert!(
                active
                    .sections
                    .iter()
                    .flat_map(|section| &section.cards)
                    .all(|card| card.unread_at.is_none()),
                "the session already being read contributes unread activity"
            );
        }
    }
}

#[test]
fn a_waiting_grandchild_lifts_its_root_into_needs_you_without_listing_child_rows() {
    let list = world(
        vec![
            summary("parent", 1, json!({})),
            summary("child", 2, json!({"parentSessionId":"parent"})),
            summary(
                "deep",
                3,
                json!({"parentSessionId":"child", "needsInput":true}),
            ),
            summary("idle", 100, json!({})),
        ],
        &[],
        &[],
        &[],
    );
    let shown = shown_at(&list, NavigatorBucket::All, Some("parent"), 100);
    assert_eq!(shown.counts.needs, 1);
    assert_eq!(shown.counts.idle, 1);
    let cards = shown
        .sections
        .iter()
        .flat_map(|section| &section.cards)
        .collect::<Vec<_>>();
    assert_eq!(
        cards
            .iter()
            .map(|card| card.id.as_str())
            .collect::<Vec<_>>(),
        ["parent", "idle"]
    );
    assert!(cards[0].needs_approval);
    assert_eq!(
        live_priorities(&list, Some("parent"))["parent"],
        minicode_app_client::rules::session_list::SESSION_PRIORITY.needs
    );
}

#[test]
fn a_working_descendant_lifts_an_idle_root_but_an_unrelated_wait_does_not() {
    let list = world(
        vec![
            summary("parent", 1, json!({})),
            summary(
                "child",
                2,
                json!({"parentSessionId":"parent", "status":"running"}),
            ),
            summary("other", 3, json!({"needsInput":true})),
        ],
        &[],
        &[],
        &[],
    );
    let shown = shown_at(&list, NavigatorBucket::All, None, 100);
    assert_eq!(shown.counts.needs, 1);
    assert_eq!(shown.counts.working, 1);
    let parent = shown
        .sections
        .iter()
        .flat_map(|section| &section.cards)
        .find(|card| card.id == "parent")
        .expect("root row");
    assert!(!parent.needs_approval);
    assert_eq!(
        live_priorities(&list, None)["parent"],
        minicode_app_client::rules::session_list::SESSION_PRIORITY.working
    );
}

#[test]
fn the_rail_names_direct_working_agents_without_counting_waits_sends_or_grandchildren() {
    let list = world(
        vec![
            summary("parent", 1, json!({"runningSubagents":1})),
            summary(
                "child",
                2,
                json!({"parentSessionId":"parent", "status":"running"}),
            ),
            summary(
                "background",
                3,
                json!({"parentSessionId":"parent", "backgroundAgents":2}),
            ),
            summary(
                "waiting",
                4,
                json!({"parentSessionId":"parent", "status":"running", "needsInput":true}),
            ),
            summary(
                "sending",
                5,
                json!({"parentSessionId":"parent", "sending":true}),
            ),
            summary(
                "deep",
                6,
                json!({"parentSessionId":"child", "status":"running"}),
            ),
        ],
        &[],
        &[],
        &[],
    );
    let shown = shown_at(&list, NavigatorBucket::All, None, 100);
    let parent = shown
        .sections
        .iter()
        .flat_map(|section| &section.cards)
        .find(|card| card.id == "parent")
        .expect("root row");
    assert_eq!(parent.indicator.kind, RowIndicatorKind::Needs);
    assert_eq!(parent.indicator.label.as_deref(), Some("Need approval"));
    assert_eq!(parent.label, "parent, Needs input, 3 working subagents");
}

#[test]
fn operator_extras_do_not_count_a_loaded_working_child_twice() {
    let mut list = world(
        vec![
            summary("parent", 1, json!({"runningSubagents":1})),
            summary(
                "child",
                2,
                json!({"parentSessionId":"parent", "status":"running"}),
            ),
        ],
        &[],
        &[],
        &[],
    );
    let child = list.rows().find(|row| row.id == "child").expect("child");
    let extra =
        minicode_app_client::rules::agent_tree::AgentTreeRow::of_summary(child.id.clone(), child);
    list.operator_extras.insert("parent".into(), vec![extra]);
    let shown = shown_at(&list, NavigatorBucket::All, None, 100);
    let parent = shown
        .sections
        .iter()
        .flat_map(|section| &section.cards)
        .find(|card| card.id == "parent")
        .expect("parent");
    assert_eq!(parent.indicator.label.as_deref(), Some("2 working..."));
}

#[test]
fn activity_from_another_machine_does_not_keep_a_local_parent_working() {
    let mut list = world(vec![summary("parent", 1, json!({}))], &[], &[], &[]);
    let activity = || {
        serde_json::from_value(json!([{
            "id":"child", "revision":2,
            "row":{"projectId":"unloaded", "title":"Worker", "status":"running", "needsInput":false,
                "createdAt":1, "parentSessionId":"parent"}
        }]))
        .expect("activity")
    };
    list.activity.insert(None, activity());
    list.activity.insert(Some("other".into()), activity());
    for (local, expected) in [(true, Some("1 working...")), (false, None)] {
        if !local {
            list.activity.insert(None, Vec::new());
        }
        let shown = shown_at(&list, NavigatorBucket::All, None, 100);
        let parent = shown
            .sections
            .iter()
            .flat_map(|section| &section.cards)
            .find(|card| card.id == "parent")
            .expect("parent");
        assert_eq!(parent.indicator.label.as_deref(), expected);
        assert_eq!(list.working_agents("parent"), usize::from(local));
    }
}
