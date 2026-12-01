use minicode_app_client::rules::follow_up::{
    EditHold, FollowUpMethod, HELD_ELSEWHERE_NOTICE, NOT_HELD_NOTICE, QueueView, QueuedEdit,
    SentPlace, changed_queued_message, edit_hold_notice, edit_hold_now, follow_up_method,
    force_steerable, queue_position, queued_edit_changed, queued_edit_tag, queued_steers,
    sent_place, steer_queues, steering_queued,
};
use minicode_protocol::sessions::QueuedMessage;
use minicode_protocol::settings::FollowUpBehavior;
use minicode_protocol::{HarnessId, WireError};
use serde_json::json;

const STEER: Option<FollowUpBehavior> = Some(FollowUpBehavior::Steer);
const QUEUE: Option<FollowUpBehavior> = Some(FollowUpBehavior::Queue);

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn harness(name: &str) -> HarnessId {
    name.parse().expect("a harness id")
}

fn sorted(set: std::collections::HashSet<String>) -> Vec<String> {
    let mut ids: Vec<String> = set.into_iter().collect();
    ids.sort();
    ids
}

fn refusal(reason: &str, current: Option<serde_json::Value>) -> WireError {
    serde_json::from_value(json!({
        "code": "conflict", "reason": reason, "message": "changed", "retryable": false,
        "uncertain": false, "current": current,
    }))
    .expect("a wire error")
}

mod follow_up {
    use super::*;

    #[test]
    fn sends_when_idle_steers_or_queues_while_busy_and_rewrites_an_edited_resend() {
        assert_eq!(follow_up_method(false, STEER, false), FollowUpMethod::Send);
        assert_eq!(follow_up_method(true, STEER, false), FollowUpMethod::Steer);
        assert_eq!(follow_up_method(true, QUEUE, false), FollowUpMethod::Queue);
        assert_eq!(follow_up_method(true, None, false), FollowUpMethod::Queue);
        assert_eq!(
            follow_up_method(true, STEER, true),
            FollowUpMethod::EditLastTurn
        );
    }

    #[test]
    fn steering_rows_stay_marked_only_while_queued_running_and_unpaused() {
        let queued = ids(&["a", "b"]);
        let queue = QueueView {
            ids: &queued,
            running: true,
            paused: false,
        };
        assert_eq!(sorted(steering_queued(["a", "gone"], &queue)), ["a"]);
        assert!(steering_queued([], &queue).is_empty());
        let paused = QueueView {
            paused: true,
            ..queue
        };
        assert!(steering_queued(["a", "b"], &paused).is_empty());
        let settled = QueueView {
            ids: &queued,
            running: false,
            paused: false,
        };
        assert!(steering_queued(["a", "b"], &settled).is_empty());
    }

    #[test]
    fn a_queued_messages_place_counts_every_queued_message() {
        let queued = ids(&["agent", "a", "b"]);
        assert_eq!(queue_position(&queued, "b").as_deref(), Some("3 of 3"));
        assert_eq!(queue_position(&queued, "gone"), None);
    }

    #[test]
    fn the_queue_waits_for_an_edit_only_when_idle_unpaused_and_first() {
        let queued = ids(&["a", "b"]);
        let idle = QueueView {
            ids: &queued,
            running: false,
            paused: false,
        };
        assert_eq!(queued_edit_tag(&idle, "a"), "Queue waits for this edit");
        assert_eq!(queued_edit_tag(&idle, "b"), "Editing");
        let running = QueueView {
            running: true,
            ..idle
        };
        assert_eq!(queued_edit_tag(&running, "a"), "Editing");
        let paused = QueueView {
            ids: &queued,
            running: false,
            paused: true,
        };
        assert_eq!(queued_edit_tag(&paused, "a"), "Editing");
    }

    #[test]
    fn an_edit_changed_its_message_by_trimmed_text_or_files() {
        let (before_files, same, none, other) =
            (ids(&["a.png"]), ids(&["a.png"]), ids(&[]), ids(&["b.png"]));
        let before = QueuedEdit {
            text: "Run the tests",
            files: &before_files,
        };
        let edit = |text, files| queued_edit_changed(&before, &QueuedEdit { text, files });
        assert!(!edit("Run the tests ", &same));
        assert!(edit("Run the tests twice", &same));
        assert!(edit("Run the tests", &none));
        assert!(edit("Run the tests", &other));
    }

    #[test]
    fn force_steer_and_queued_steers_follow_each_harness() {
        assert!(force_steerable(&harness("claude")));
        assert!(force_steerable(&harness("opencode")));
        assert!(!force_steerable(&harness("codex")));
        assert!(!force_steerable(&harness("pi")));
        for name in ["claude", "opencode", "pi"] {
            assert!(steer_queues(&harness(name)));
        }
        assert!(!steer_queues(&harness("codex")));
    }

    #[test]
    fn a_sent_message_shows_where_the_machine_puts_it() {
        let (claude, codex, pi) = (harness("claude"), harness("codex"), harness("pi"));
        assert_eq!(
            sent_place(false, STEER, &claude, false),
            SentPlace::Transcript
        );
        assert_eq!(sent_place(true, QUEUE, &codex, false), SentPlace::QueueLast);
        assert_eq!(sent_place(true, None, &claude, false), SentPlace::QueueLast);
        assert_eq!(
            sent_place(true, STEER, &claude, false),
            SentPlace::QueueFirst
        );
        assert_eq!(sent_place(true, STEER, &pi, false), SentPlace::QueueFirst);
        assert_eq!(
            sent_place(true, STEER, &codex, false),
            SentPlace::Transcript
        );
        assert_eq!(
            sent_place(true, STEER, &claude, true),
            SentPlace::Transcript
        );
    }

    #[test]
    fn a_granted_hold_lasts_until_the_session_shows_it_then_until_it_stops() {
        let held = EditHold::Held {
            connection: 1,
            seen: false,
        };
        assert_eq!(edit_hold_now(&held, "q1", &1, None), held);
        let seen = edit_hold_now(&held, "q1", &1, Some("q1"));
        assert_eq!(
            seen,
            EditHold::Held {
                connection: 1,
                seen: true
            }
        );
        assert_eq!(edit_hold_now(&seen, "q1", &1, Some("q1")), seen);
        assert_eq!(
            edit_hold_now(&seen, "q1", &1, None),
            EditHold::Unheld { elsewhere: false }
        );
    }

    #[test]
    fn every_hold_ends_with_its_connection() {
        let held = EditHold::Held {
            connection: 1,
            seen: false,
        };
        let lost = EditHold::Unheld { elsewhere: false };
        assert_eq!(edit_hold_now(&held, "q1", &2, Some("q1")), lost);
        let asking = EditHold::Asking { connection: 1 };
        assert_eq!(edit_hold_now(&asking, "q1", &2, Some("q1")), lost);
        assert_eq!(edit_hold_now(&asking, "q1", &1, Some("q1")), asking);
    }

    #[test]
    fn only_an_edit_without_a_hold_gets_a_notice() {
        let held: EditHold<u64> = EditHold::Held {
            connection: 1,
            seen: false,
        };
        assert_eq!(edit_hold_notice(&held), None);
        assert_eq!(
            edit_hold_notice::<u64>(&EditHold::Unheld { elsewhere: true }),
            Some(HELD_ELSEWHERE_NOTICE)
        );
        assert_eq!(
            edit_hold_notice::<u64>(&EditHold::Unheld { elsewhere: false }),
            Some(NOT_HELD_NOTICE)
        );
    }

    #[test]
    fn the_newer_message_comes_only_from_a_changed_message_refusal() {
        let newer = json!({ "id": "q1", "text": "From the phone", "attachments": [
            { "path": "/w/a.png", "name": "a.png", "mimeType": "image/png", "kind": "image", "size": 1 }
        ] });
        let expected: QueuedMessage = serde_json::from_value(newer.clone()).expect("a message");
        assert_eq!(
            changed_queued_message(Some(&refusal(
                "queued_message_changed",
                Some(newer.clone())
            ))),
            Some(expected)
        );
        assert_eq!(
            changed_queued_message(Some(&refusal("queued_message_changed", None))),
            None
        );
        assert_eq!(
            changed_queued_message(Some(&refusal("queue_held", Some(newer)))),
            None
        );
        assert_eq!(changed_queued_message(None), None);
    }

    #[test]
    fn queued_steers_name_the_steers_a_harness_takes_at_its_next_step() {
        let messages: Vec<QueuedMessage> = serde_json::from_value(json!([
            { "id": "s", "text": "", "followUp": "steer" },
            { "id": "q", "text": "", "followUp": "queue" },
            { "id": "n", "text": "" }
        ]))
        .expect("messages");
        for name in ["claude", "opencode", "pi"] {
            assert_eq!(queued_steers(&messages, &harness(name)), ["s"]);
        }
        assert!(queued_steers(&messages, &harness("codex")).is_empty());
    }
}
