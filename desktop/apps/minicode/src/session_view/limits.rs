use super::*;

impl SessionView {
    pub(super) fn render_cli_sign_in(&self, theme: &Theme, cx: &App) -> Option<gpui::AnyElement> {
        self.cli_sign_in_notice(cx)
            .map(|notice| crate::session_notice::notice_row("provider-cli-recovery", theme, notice))
    }

    pub(super) fn cli_sign_in_notice(&self, cx: &App) -> Option<Notice> {
        use minicode_app_client::rules::{
            harness_login::latest_turn_needs_harness_login, labels::harness_title,
        };
        let session = &self.live.value()?.session;
        if !latest_turn_needs_harness_login(&session.blocks) {
            return None;
        }
        let machine = self
            .composer
            .read(cx)
            .selected_machine()
            .map(|machine| machine.name.as_str())
            .unwrap_or(
                if self.machine.id == minicode_connection::machines::MachineId::local() {
                    "this Mac"
                } else {
                    "the selected machine"
                },
            );
        Some(Notice {
            text: format!(
                "Sign in with the {} CLI on {machine}.",
                harness_title(&session.harness).unwrap_or(session.harness.as_str())
            ),
            detail: None,
            alert: true,
            actions: Vec::new(),
            disabled: false,
        })
    }

    pub(super) fn wake_for_limit(&mut self, cx: &mut Context<Self>) {
        let now = unix_ms();
        let wait = self
            .live
            .value()
            .and_then(|host| host.session.usage_limit.as_ref())
            .filter(|limit| waiting(limit, now))
            .and_then(|limit| limit.resets_at)
            .map(|at| TICK.min(Duration::from_millis((at - now) as u64)));
        self.limit_wake = wait.map(|wait| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(wait).await;
                let _ = view.update(cx, |view, cx| {
                    view.wake_for_limit(cx);
                    cx.notify();
                });
            })
        });
    }

    fn dismiss_usage_limit(&mut self, cx: &mut Context<Self>) {
        let request = self.machine.request::<SessionsUsageLimitUpdate>(
            SessionUsageLimitUpdateParams {
                session_id: self.key.session_id.clone(),
                dismiss: true,
                app: None,
            },
            cx,
        );
        cx.spawn(async move |view, cx| {
            if let Err(error) = request.await {
                let _ = view.update(cx, |view, cx| {
                    view.problem(format!("Updating the usage limit failed: {error}"), cx)
                });
            }
        })
        .detach();
    }

    fn resume_after_limit(&mut self, cx: &mut Context<Self>) {
        if self.composer.read(cx).is_busy()
            || self.live.value().is_none_or(|host| {
                host.archived
                    || host
                        .session
                        .usage_limit
                        .as_ref()
                        .is_none_or(|limit| waiting(limit, unix_ms()))
            })
        {
            return;
        }
        self.continue_turn(None, cx);
    }

    pub(super) fn render_limit(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let session = &self.live.value()?.session;
        let limit = session.usage_limit.as_ref()?;
        let view = cx.entity().downgrade();
        let resume = view.clone();
        Some(usage_limit_notice(
            theme,
            limit,
            unix_ms(),
            &self.clock,
            LimitActions {
                resume: Rc::new(move |_, cx| {
                    let _ = resume.update(cx, |view, cx| view.resume_after_limit(cx));
                }),
                dismiss: Rc::new(move |_, cx| {
                    let _ = view.update(cx, |view, cx| view.dismiss_usage_limit(cx));
                }),
            },
        ))
    }
}
