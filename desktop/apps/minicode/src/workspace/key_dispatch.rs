use std::time::{Duration, Instant};

use gpui::{Context, KeyDownEvent, Window};

use super::Workspace;
use super::tabs::ComposerKeys;
use crate::shortcuts::Invoke;

const ARCHIVE: &str = "Session: Archive";
const REPEAT_WINDOW: Duration = Duration::from_millis(80);
const LIST_NAVIGATION: [&str; 4] = [
    "Session: Previous in Current Tab",
    "Session: Next in Current Tab",
    "Project: Previous",
    "Project: Next",
];

#[derive(Default)]
pub(super) struct KeyDispatch {
    archive_pending: bool,
    last: Option<(&'static str, Instant)>,
}

fn repeat_name(command: &str) -> Option<&'static str> {
    Some(match command {
        "Session: New" | "App: New Session" => "new",
        "Tab: Close Others" => "close-others",
        "Tab: Close All" => "close-all",
        "Tab: Close" => "close",
        "Tab: Next" | "Tab: Cycle Next" => "next",
        "Tab: Previous" | "Tab: Cycle Previous" => "prev",
        "Tab: Back" => "back",
        "Tab: Forward" => "forward",
        "Terminal: New" => "new-terminal",
        "Terminal: New Tab" => "new-terminal-tab",
        "Terminal: Toggle Dock" => "toggle-terminal",
        "Session: Previous in Current Tab" => "prev-session-in-tab",
        "Session: Next in Current Tab" => "next-session-in-tab",
        "Project: Previous" => "prev-project",
        "Project: Next" => "next-project",
        _ => return None,
    })
}

impl KeyDispatch {
    fn repeats(&mut self, command: &str, now: Instant) -> bool {
        let Some(name) = repeat_name(command) else {
            return false;
        };
        if self
            .last
            .is_some_and(|(last, at)| last == name && now.duration_since(at) < REPEAT_WINDOW)
        {
            return true;
        }
        self.last = Some((name, now));
        false
    }
}

impl Workspace {
    pub(super) fn dispatched(
        &mut self,
        action: &Invoke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.command == ARCHIVE && self.workspace_keys_free(ComposerKeys::Always, window, cx) {
            self.key_dispatch.archive_pending = true;
            cx.propagate();
            return;
        }
        if LIST_NAVIGATION.contains(&action.command.as_str())
            && !self.workspace_keys_free(ComposerKeys::WhenEmpty, window, cx)
        {
            cx.propagate();
            return;
        }
        let now = cx.background_executor().now();
        if self.key_dispatch.repeats(&action.command, now) {
            return;
        }
        self.invoke(action, window, cx);
    }

    pub(super) fn archive_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !std::mem::take(&mut self.key_dispatch.archive_pending) {
            return;
        }
        cx.stop_propagation();
        if !event.is_held {
            self.invoke(
                &Invoke {
                    command: ARCHIVE.into(),
                },
                window,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::KeyDispatch;

    #[test]
    fn a_tab_command_repeated_within_80_ms_runs_once_as_reacts_run_debounce_does() {
        let mut keys = KeyDispatch::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert!(!keys.repeats("Tab: Next", at(0)));
        assert!(keys.repeats("Tab: Cycle Next", at(79)));
        assert!(!keys.repeats("Tab: Previous", at(90)));
        assert!(!keys.repeats("Tab: Next", at(100)));
        assert!(!keys.repeats("Tab: Next", at(180)));
        assert!(!keys.repeats("App: Toggle Sidebar", at(181)));
        assert!(!keys.repeats("App: Toggle Sidebar", at(182)));
    }
}
