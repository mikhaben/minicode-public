use gpui::{Div, ParentElement, Styled, div, linear_color_stop, linear_gradient, px};
use minicode_connection::minicode_protocol::HarnessId;
use minicode_theme::{RADIUS_DESKTOP, Theme, provider_tint};

pub(crate) fn header(harness: &str, theme: &Theme) -> Div {
    let tint = provider_tint(harness);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(14.))
        .border_b_1()
        .border_color(theme.stroke_separator)
        .bg(linear_gradient(
            90.,
            linear_color_stop(tint.opacity(0.075), 0.),
            linear_color_stop(tint.opacity(0.), 0.55),
        ))
}

pub(crate) fn logo(harness: &str, theme: &Theme) -> Div {
    tile(harness).child(minicode_ui::harness::harness_mark(
        &HarnessId::new(harness),
        px(21.),
        theme.text_secondary,
    ))
}

fn tile(harness: &str) -> Div {
    let tint = provider_tint(harness);
    div()
        .size(px(34.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(RADIUS_DESKTOP.md)
        .bg(tint.opacity(0.12))
        .border_1()
        .border_color(tint.opacity(0.22))
}
