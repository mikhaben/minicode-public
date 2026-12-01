use super::*;

impl SessionView {
    pub(super) fn find_query(&self, cx: &App) -> String {
        self.find.field.read(cx).text().to_owned()
    }

    pub fn find(&self) -> &TranscriptFind {
        &self.find
    }

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        let field = self.find.field.clone();
        field.update(cx, |field, cx| {
            let end = field.text().len();
            field.select_range(0..end, cx);
        });
        window.focus(&field.focus_handle(cx), cx);
        self.refind(cx);
        cx.notify();
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.shown = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn find_changed(&mut self, cx: &mut Context<Self>) {
        self.find.active = 0;
        self.refind(cx);
    }

    pub fn find_step(&mut self, direction: isize, cx: &mut Context<Self>) {
        self.find.step(direction);
        self.show_find_match(cx);
    }

    pub(super) fn refind(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        let query = self.find_query(cx);
        self.find.matches = self
            .live
            .value()
            .map(|host| find_blocks(&host.session.blocks, &query))
            .unwrap_or_default();
        self.show_find_match(cx);
    }

    pub(super) fn show_find_match(&mut self, cx: &mut Context<Self>) {
        let selected = self.find.selected().map(str::to_owned);
        if selected != self.find.shown {
            if let Some(block_id) = &selected
                && !self.find_in_history(block_id, cx)
            {
                let row = self.transcript.row_of_block(block_id);
                self.transcript.feed().glide().stop();
                self.inset = jump(self.transcript.feed().state(), row).map(|row| (row, FIND_INSET));
            }
            self.find.shown = selected;
        }
        cx.notify();
    }

    pub(super) fn invoke(&mut self, action: &Invoke, window: &mut Window, cx: &mut Context<Self>) {
        match action.command.as_str() {
            "Editor: Find" => self.open_find(window, cx),
            "Editor: Find Next" if self.find.open => self.find_step(1, cx),
            "Editor: Find Previous" if self.find.open => self.find_step(-1, cx),
            _ => cx.propagate(),
        }
    }

    pub(super) fn find_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.find.open {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" {
            cx.stop_propagation();
            self.close_find(window, cx);
        } else if keystroke.key == "enter"
            && keystroke.modifiers.shift
            && self.find.field.focus_handle(cx).is_focused(window)
        {
            cx.stop_propagation();
            self.find_step(-1, cx);
        }
    }

    pub(super) fn render_find_bar(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.find.open {
            return None;
        }
        let view = cx.entity().downgrade();
        let previous = view.clone();
        let next = view.clone();
        Some(find_bar(
            theme,
            &self.find,
            &self.find_query(cx),
            BarActions {
                previous: Rc::new(move |_, cx| {
                    let _ = previous.update(cx, |view, cx| view.find_step(-1, cx));
                }),
                next: Rc::new(move |_, cx| {
                    let _ = next.update(cx, |view, cx| view.find_step(1, cx));
                }),
                close: Rc::new(move |window, cx| {
                    let _ = view.update(cx, |view, cx| view.close_find(window, cx));
                }),
            },
            cx,
        ))
    }
}
