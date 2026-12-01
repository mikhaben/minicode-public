use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Div, ElementId, InteractiveElement, OngoingScroll, ParentElement, Pixels, ScrollHandle,
    StatefulInteractiveElement, Styled, div,
};

use super::{Context, Markdown};
use crate::scrollbar::{ScrollbarState, horizontal_scroll_handle_bar};

#[derive(Clone, Default)]
pub(super) struct CodeScroll {
    handle: ScrollHandle,
    bar: ScrollbarState,
    gesture: Rc<RefCell<OngoingScroll>>,
}

#[derive(Clone, Default)]
pub struct CodeScrolls(Rc<RefCell<HashMap<(ElementId, usize), CodeScroll>>>);

impl CodeScrolls {
    fn fence(&self, markdown: &ElementId, ordinal: usize) -> CodeScroll {
        self.0
            .borrow_mut()
            .entry((markdown.clone(), ordinal))
            .or_default()
            .clone()
    }
}

impl Markdown {
    pub fn code_scrolls(mut self, scrolls: CodeScrolls) -> Self {
        self.code_scrolls = Some(scrolls);
        self
    }
}

impl Context<'_> {
    pub(super) fn next_code_scroll(&self) -> CodeScroll {
        let ordinal = self.fences.get();
        self.fences.set(ordinal + 1);
        self.scrolls.fence(&self.markdown_id, ordinal)
    }

    pub(super) fn code_scroller(&self, id: ElementId, scroll: CodeScroll, code: Div) -> Div {
        let colors = self.look.code.bar;
        let handle = scroll.handle.clone();
        let gesture = scroll.gesture.clone();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id(id)
                    .debug_selector(|| "markdown-code-scroll".into())
                    .flex()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll.handle)
                    .on_scroll_wheel(move |event, window, cx| {
                        let mut delta = event.delta.pixel_delta(window.line_height());
                        if event.delta.precise() {
                            gesture.borrow_mut().filter(&mut delta, event.touch_phase);
                        }
                        if delta.x.abs() > delta.y.abs() && handle.max_offset().x > Pixels::ZERO {
                            cx.stop_propagation();
                        }
                    })
                    .child(
                        code.flex_none()
                            .debug_selector(|| "markdown-code-lines".into()),
                    ),
            )
            .child(horizontal_scroll_handle_bar(
                &scroll.handle,
                &scroll.bar,
                colors,
            ))
    }
}
