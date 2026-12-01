use gpui::{AnyWindowHandle, App, Context, FocusHandle, Window};

use super::Composer;

impl Composer {
    pub(super) fn drawn_in(&mut self, window: AnyWindowHandle) {
        self.window = Some(window);
    }

    pub(super) fn focus_soon(&self, focus: FocusHandle, cx: &mut Context<Self>) {
        self.soon(move |window, cx| window.focus(&focus, cx), cx);
    }

    pub(super) fn soon(
        &self,
        run: impl FnOnce(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(window) = self.window else {
            return;
        };
        cx.defer(move |cx| {
            let _closed = window.update(cx, |_, window, cx| run(window, cx));
        });
    }
}
