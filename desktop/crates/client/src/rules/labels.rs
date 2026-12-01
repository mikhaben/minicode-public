use minicode_protocol::HarnessId;
use minicode_protocol::sessions::RuntimeMode;

pub fn harness_title(harness: &HarnessId) -> Option<&'static str> {
    match harness.as_str() {
        "claude" => Some("Claude Code"),
        "codex" => Some("Codex"),
        "opencode" => Some("OpenCode"),
        "pi" => Some("Pi"),
        _ => None,
    }
}

pub fn harness_title_text(harness: &str) -> String {
    harness_title(&HarnessId::new(harness)).map_or_else(|| harness.to_owned(), str::to_owned)
}

fn harness_session_key(harness: &str) -> &str {
    match harness {
        "claude" => "claude-code",
        known @ ("codex" | "opencode" | "pi") => known,
        other => other,
    }
}

pub fn session_id_line(
    session_id: &str,
    harness: &str,
    harness_session_id: Option<&str>,
) -> String {
    match harness_session_id.filter(|id| !id.is_empty()) {
        Some(own) => format!(
            "minicode-session-id:{session_id} {}-session-id:{own}",
            harness_session_key(harness)
        ),
        None => format!("minicode-session-id:{session_id}"),
    }
}

pub fn handoff_label(from: &HarnessId, messages: u32, omitted: u32) -> String {
    let title = harness_title(from).unwrap_or(from.as_str());
    let noun = if messages == 1 { "message" } else { "messages" };
    let omitted = if omitted > 0 {
        format!(" \u{b7} {omitted} omitted")
    } else {
        String::new()
    };
    format!("Continued from {title} \u{b7} {messages} {noun}{omitted}")
}

pub fn session_display_title<'t>(title: &'t str, harness: &HarnessId) -> &'t str {
    minicode_display::session_title::session_display_title(
        title,
        *harness,
        harness_title(harness).unwrap_or(harness.as_str()),
    )
}

pub fn app_label(app: &str) -> &str {
    match app {
        "minicode" => "Minicode",
        "minibot" => "Mini",
        other => other,
    }
}

pub const RUNTIME_MODES: [RuntimeMode; 4] = [
    RuntimeMode::Supervised,
    RuntimeMode::AutoAcceptEdits,
    RuntimeMode::Auto,
    RuntimeMode::FullAccess,
];

pub fn runtime_mode_label(mode: RuntimeMode) -> &'static str {
    match mode {
        RuntimeMode::Supervised | RuntimeMode::Unknown => "Supervised",
        RuntimeMode::AutoAcceptEdits => "Auto-accept edits",
        RuntimeMode::Auto => "Auto",
        RuntimeMode::FullAccess => "Full access",
    }
}

pub fn runtime_mode_hint(mode: RuntimeMode) -> &'static str {
    match mode {
        RuntimeMode::Supervised | RuntimeMode::Unknown => "Ask before commands and file changes.",
        RuntimeMode::AutoAcceptEdits => "Auto-approve edits, ask before other actions.",
        RuntimeMode::Auto => "An AI reviewer can approve or deny actions.",
        RuntimeMode::FullAccess => {
            "Allow commands, edits, and supported MCP confirmations without prompts."
        }
    }
}
