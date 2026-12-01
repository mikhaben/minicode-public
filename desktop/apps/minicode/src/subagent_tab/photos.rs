use super::*;
use minicode_ui::modal::Phase;
use minicode_ui::photos::Decoded;
use minicode_ui::viewer::{Viewing, viewer};

impl SubagentTab {
    pub(super) fn open_photo(
        &mut self,
        image: Decoded,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.viewer_opener = window.focused(cx);
        self.viewing = Some(Viewing {
            image,
            name,
            phase: Phase::Entering,
            since: cx.background_executor().now(),
        });
        self.viewer_focus.focus(window, cx);
        cx.notify();
    }

    fn close_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewing = None;
        if let Some(opener) = self.viewer_opener.take() {
            window.focus(&opener, cx);
        }
        cx.notify();
    }

    pub(super) fn render_photo(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let viewing = self.viewing.as_ref()?;
        let tab = cx.weak_entity();
        Some(viewer(
            &crate::photos::viewer_look(theme(cx)),
            window,
            cx,
            viewing,
            &self.viewer_focus,
            move |window, cx| {
                let _ = tab.update(cx, |tab, cx| tab.close_photo(window, cx));
            },
        ))
    }
}
