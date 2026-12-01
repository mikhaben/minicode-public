use super::*;
use minicode_connection::minicode_protocol::backend::BackendPermissionsTopic;

impl SessionView {
    pub fn reread_permissions_on_activation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._activation = Some(cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.permissions = None;
                view.read_permissions_for_a_start_timeout(cx);
            }
        }));
    }

    pub(super) fn read_permissions_for_a_start_timeout(&mut self, cx: &mut Context<Self>) {
        if !self.transcript.has_start_timeout() {
            self.permissions = None;
            return;
        }
        if self.permissions.is_some() {
            return;
        }
        let subscribed = self
            .machine
            .subscribe::<BackendPermissionsTopic>(NoParams::default(), cx);
        self.permissions = Some(cx.spawn(async move |view, cx| {
            let mut subscription = match subscribed {
                Ok(subscription) => subscription,
                Err(error) => {
                    let _ = view.update(cx, |view, cx| {
                        view.error = Some(format!("Couldn't read permissions: {error}"));
                        cx.notify();
                    });
                    return;
                }
            };
            while let Some(step) = subscription.next().await {
                let result = view.update(cx, |view, cx| {
                    match step {
                        Ok(Step::Snapshot { data, .. } | Step::Event { data, .. }) => {
                            view.transcript.set_start_help(start_help(&data))
                        }
                        Ok(Step::End { reason, .. }) => {
                            view.error = Some(format!(
                                "Permissions updates stopped: {}",
                                end_reason(reason)
                            ))
                        }
                        Err(error) => {
                            view.error = Some(format!("Couldn't read permissions: {error}"))
                        }
                        Ok(_) => return,
                    }
                    cx.notify();
                });
                if result.is_err() {
                    return;
                }
            }
        }));
    }
}
