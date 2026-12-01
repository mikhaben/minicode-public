use super::*;

#[test]
fn a_warm_codex_turn_only_uses_its_current_matching_limit_window() {
    fn report(core: &mut Core, id: &str, resets_at: Option<i64>) {
        notify(
            core,
            "account/rateLimits/updated",
            json!({"rateLimits": {
                "limitId": id, "primary": resets_at.map(|r| json!({"usedPercent": 100, "resetsAt": r})),
                "secondary": null
            }}),
        );
    }
    fn refused(core: &mut Core, turn: &str) -> Vec<Option<i64>> {
        notify(core, "turn/completed", json!({"threadId": THREAD, "turn": {
            "id": turn, "status": "failed", "error": {
                "message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"
            }
        }}))
        .into_iter()
        .filter_map(|event| match event {
            HarnessEvent::UsageLimited { resets_at } => Some(resets_at),
            _ => None,
        })
        .collect()
    }
    const RESET_SECS: i64 = 2_100_000_000;
    let mut core = running();
    report(&mut core, "codex", Some(RESET_SECS));
    report(&mut core, "unrelated", Some(RESET_SECS + 300));
    assert_eq!(refused(&mut core, "turn_1"), [Some(RESET_SECS * 1000)]);
    report(&mut core, "codex", Some(RESET_SECS + 100));
    let next = core.begin_turn(false, &TurnConfig::default());
    report(&mut core, "codex", Some(RESET_SECS + 200));
    core.accepted(next, Some("turn_2"));
    assert_eq!(refused(&mut core, "turn_2"), [None]);
    start(&mut core, "turn_3");
    report(&mut core, "codex", Some(RESET_SECS));
    report(&mut core, "codex", None);
    assert_eq!(refused(&mut core, "turn_3"), [None]);
    start(&mut core, "turn_4");
    report(&mut core, "codex", Some(RESET_SECS));
    notify(
        &mut core,
        "error",
        json!({"error": {"message": "Reconnecting... 1/5"}, "willRetry": true}),
    );
    assert_eq!(refused(&mut core, "turn_4"), [None]);
}
