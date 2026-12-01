use super::*;
use crate::rail::{Item, RailKey};
use gpui::{AnyElement, IntoElement, Styled, prelude::*};

impl Workspace {
    pub(in crate::workspace) fn sticky_rail_header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.rail.state();
        let top = state.logical_scroll_top();
        let end = top.item_ix.min(self.rail_items.len().checked_sub(1)?);
        let index = self.rail_items[..=end]
            .iter()
            .rposition(|item| matches!(item.key, RailKey::Header(_)))?;
        let chrome = self.chrome_in_rail_list(cx);
        let pad = crate::rail::list_pad_top(chrome);
        let lead = if index == 0 && chrome {
            self.rail_chrome_height.get()
        } else {
            px(0.)
        };
        if index == top.item_ix && top.offset_in_item <= lead {
            return None;
        }
        let crate::rail::Item::Header { expanded, .. } = &self.rail_items[index].item else {
            return None;
        };
        if !expanded {
            return None;
        }
        let viewport = state.viewport_bounds();
        let next = self
            .rail_items
            .iter()
            .enumerate()
            .skip(end + 1)
            .find(|(_, item)| matches!(item.item, Item::Header { .. }))
            .and_then(|(index, _)| state.bounds_for_item(index));
        let offset = next
            .map(|bounds| {
                (bounds.top() - viewport.top() - pad - px(crate::rail::HEADER_HEIGHT)).min(px(0.))
            })
            .unwrap_or(px(0.));
        let look = *theme(cx);
        Some(
            div()
                .absolute()
                .top(offset)
                .left_0()
                .right_0()
                .pt(pad)
                .debug_selector(|| "sticky-session-heading".into())
                .occlude()
                .bg(crate::glass::sticky_fill(&look, self.glass, cx))
                .child(crate::rail::render_sticky_item(
                    self,
                    &self.rail_items[index],
                    self.item_unreachable(&self.rail_items[index].item),
                    &look,
                    window,
                    cx,
                ))
                .into_any_element(),
        )
    }
}
