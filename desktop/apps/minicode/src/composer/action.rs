use gpui::{AnyElement, App, Context, Role, Window, div, prelude::*, px};
use minicode_app_client::rules::composer_action::ComposerPrimaryAction;
use minicode_theme::RADIUS_DESKTOP;
use minicode_ui::a11y::Named;
use minicode_ui::focus::TracksButton;
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::tooltip::tooltip;
use minicode_ui::{focus, theme};

use super::{ACTION_SIZE, Composer, ComposerEvent, SEND_ICON, TOOLBAR_GAP};

const SEND_STROKE: f32 = 2.25;

pub(super) struct WaitingMessage {
    text: String,
    outgoing: String,
    opposite: bool,
    changed: bool,
}

pub(crate) fn send_glyph(ink: gpui::Hsla) -> Icon {
    Icon::new(HugeIcon::ArrowUp, px(SEND_ICON), ink).stroke(SEND_STROKE)
}

impl Composer {
    pub(super) fn hold_message(&mut self, opposite: bool, cx: &mut Context<Self>) {
        if self.can_wait_to_send(cx) {
            let text = self.field.read(cx).text().to_owned();
            if let Some(outgoing) = self.leading_command(text.clone(), cx) {
                self.waiting_message = Some(WaitingMessage {
                    text,
                    outgoing,
                    opposite,
                    changed: false,
                });
                self.sync_lock(cx);
                cx.emit(ComposerEvent::QueueStateChanged);
            }
        }
    }

    pub(super) fn draft_text_changed(&mut self, cx: &App) {
        let text = self.field.read(cx).text();
        if let Some(waiting) = &mut self.waiting_message
            && waiting.text != text
        {
            waiting.changed = true;
        }
    }

    pub(super) fn draft_files_changed(&mut self) {
        if !self.files.is_empty()
            && let Some(waiting) = &mut self.waiting_message
        {
            waiting.changed = true;
        }
    }

    fn has_waitable_draft(&self, cx: &App) -> bool {
        let text = self.field.read(cx).text();
        !text.trim().is_empty()
            && !text.trim_start().starts_with('/')
            && self.files.is_empty()
            && self.note.is_none()
            && !self.has_inbox_card()
            && !self.editing
    }

    pub(super) fn can_wait_to_send(&self, cx: &App) -> bool {
        self.waiting_message.is_none()
            && !self.session_read_failed
            && !self.locked_outside_loading()
            && !self.send_disabled
            && !self.holding()
            && self.has_waitable_draft(cx)
    }

    pub fn await_session(&mut self, cx: &mut Context<Self>) {
        self.awaiting_session = true;
        self.set_loading(true, cx);
    }

    pub fn waiting_text(&self) -> Option<&str> {
        self.waiting_message
            .as_ref()
            .map(|waiting| waiting.text.as_str())
    }

    pub fn session_failed(&mut self, cx: &mut Context<Self>) {
        self.awaiting_session = true;
        self.session_read_failed = true;
        self.waiting_message = None;
        self.sync_lock(cx);
    }

    pub fn session_loaded(
        &mut self,
        writable: bool,
        generation: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if !self.awaiting_session {
            return;
        }
        self.awaiting_session = false;
        self.session_read_failed = false;
        let waiting = self.waiting_message.take();
        self.sync_lock(cx);
        if let Some(waiting) = waiting {
            if writable
                && !waiting.changed
                && self.field.read(cx).text() == waiting.text
                && self.has_waitable_draft(cx)
                && self.menus.read(cx).outgoing(&waiting.text) == waiting.outgoing
                && !self.models_pending(cx)
                && !self.locked()
                && !self.send_disabled
                && !self.holding()
            {
                if let Some(generation) = generation {
                    cx.emit(ComposerEvent::Replay {
                        text: waiting.outgoing,
                        opposite: waiting.opposite,
                        generation,
                    });
                } else {
                    self.emit_with_files(waiting.outgoing, waiting.opposite, Vec::new(), cx);
                }
            } else {
                self.show_notice("Check your draft before sending.".into(), cx);
            }
        }
    }

    pub fn locked(&self) -> bool {
        self.loading || self.locked_outside_loading()
    }

    fn locked_outside_loading(&self) -> bool {
        self.uploading
            || self.switching_worktree.is_some()
            || self
                .draft_workspace
                .as_ref()
                .is_some_and(super::draft_workspace::DraftWorkspace::changing)
    }

    pub fn await_connection(&mut self, cx: &mut Context<Self>) {
        if !self.awaiting_session {
            self.awaiting_session = true;
            self.sync_lock(cx);
        }
    }

    pub(super) fn sync_lock(&mut self, cx: &mut Context<Self>) {
        let locked = self.locked() && !(self.awaiting_session && self.waiting_message.is_none());
        self.field
            .update(cx, |field, cx| field.set_disabled(locked, cx));
        self.sync_workspace_enabled(cx);
        cx.notify();
    }

    pub(super) fn render_action(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = *theme(cx);
        let action = self.primary_action(cx);
        match action {
            ComposerPrimaryAction::Undo => self
                .render_undo(&theme, window, cx)
                .unwrap_or_else(|| self.render_send(false, window, cx)),
            ComposerPrimaryAction::Stop => self.render_stop(&theme, window, cx),
            ComposerPrimaryAction::DisabledSend => self.render_send(false, window, cx),
            ComposerPrimaryAction::Send if self.busy || self.stops_all() => div()
                .flex()
                .items_center()
                .gap(px(TOOLBAR_GAP))
                .when(self.is_armed(), |pair| {
                    pair.child(self.render_stop(&theme, window, cx))
                })
                .child(self.render_send(true, window, cx))
                .into_any_element(),
            ComposerPrimaryAction::Send => {
                let enabled = self.has_value(cx);
                self.render_send(enabled, window, cx)
            }
        }
    }

    fn render_send(
        &self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme(cx);
        let id = "composer-send";
        let (fill, ink) = if enabled {
            (theme.accent, theme.on_accent)
        } else {
            (theme.accent_off, theme.on_accent_off)
        };
        let button = div()
            .id(id)
            .debug_selector(|| "composer-send".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ACTION_SIZE))
            .rounded_full()
            .bg(fill)
            .named(Role::Button, self.send_label(cx))
            .tooltip(tooltip(self.send_label(cx)))
            .child(send_glyph(ink));
        if !enabled {
            return button.into_any_element();
        }
        let focus = focus::tab_stop(id, window, cx);
        let ring = focus
            .is_focus_visible(window)
            .then(|| focus::ring(RADIUS_DESKTOP.pill, px(0.), theme.accent));
        let hover = theme.accent_hover;
        button
            .track_button(&focus)
            .children(ring)
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(|composer, _, _, cx| composer.send(false, cx)))
            .into_any_element()
    }
}
