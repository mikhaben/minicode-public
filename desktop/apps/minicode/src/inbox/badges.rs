use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use minicode_connection::minicode_protocol::sessions::{LinkedWorkItem, WorkItemKind};
use minicode_theme::{RADIUS_DESKTOP, Theme};
use minicode_ui::icon::{HugeIcon, Icon};

use minicode_ui::a11y::Named;
use minicode_ui::focus::Reachable;
use minicode_ui::type_scale::{PX_11, TypeScaled};

pub fn short_kind(kind: WorkItemKind) -> &'static str {
    if kind == WorkItemKind::Pr {
        "PR"
    } else {
        "issue"
    }
}

pub fn badge_label(linked: &LinkedWorkItem) -> String {
    format!("Open {} #{}", short_kind(linked.kind), linked.number)
}

pub fn badge_tooltip(linked: &LinkedWorkItem) -> String {
    format!(
        "{} beside this session (⌘-click for GitHub)",
        badge_label(linked)
    )
}

pub fn work_item_badge(
    session_id: &str,
    linked: &LinkedWorkItem,
    theme: &Theme,
    on_open: impl Fn(&LinkedWorkItem, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let item = linked.clone();
    let link = theme.link;
    div()
        .id(SharedString::from(format!("work-item-badge-{session_id}")))
        .named(Role::Button, SharedString::from(badge_label(linked)))
        .tooltip(minicode_ui::tooltip::tooltip(badge_tooltip(linked)))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .rounded(RADIUS_DESKTOP.xs)
        .px(px(2.))
        .text_step(PX_11)
        .font_features(minicode_ui::text::tabular_nums())
        .text_color(link)
        .cursor_pointer()
        .reachable(minicode_ui::focus::minicode_outline(theme))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Middle, {
            let url = linked.url.clone();
            move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            }
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            if event.modifiers().platform || event.modifiers().control {
                cx.open_url(&item.url);
            } else {
                on_open(&item, window, cx);
            }
        })
        .child(Icon::new(
            if linked.kind == WorkItemKind::Pr {
                HugeIcon::GitPullRequest
            } else {
                HugeIcon::CircleDot
            },
            px(12.),
            link,
        ))
        .child(format!("#{}", linked.number))
        .into_any_element()
}

pub fn linked_update_tooltip(linked: &LinkedWorkItem) -> String {
    format!(
        "Linked {} updated since this session",
        short_kind(linked.kind)
    )
}

pub fn linked_update_dot(session_id: &str, linked: &LinkedWorkItem, theme: &Theme) -> AnyElement {
    div()
        .id(SharedString::from(format!("linked-update-{session_id}")))
        .debug_selector({
            let selector = format!("linked-update-{session_id}");
            move || selector
        })
        .named(Role::Image, "Linked work item updated")
        .tooltip(minicode_ui::tooltip::tooltip(linked_update_tooltip(linked)))
        .flex_none()
        .size(px(6.))
        .rounded_full()
        .bg(theme.text)
        .into_any_element()
}
