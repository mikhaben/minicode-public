use gpui::{
    AnyView, App, AppContext, Context, IntoElement, ParentElement, Pixels, Render, SharedString,
    Styled, Window, div, px,
};
use minicode_theme::{RADIUS_DESKTOP, SHADOW_FLOAT};

use crate::theme::theme;
use crate::type_scale::{PX_11, TextStep, TypeScaled};

const TEXT: TextStep = PX_11;
const PADDING_X: Pixels = px(6.);
const PADDING_Y: Pixels = px(3.);
const LONG_WIDTH: Pixels = px(320.);

pub struct Tooltip {
    text: SharedString,
    wrap: Option<Pixels>,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let frame = div();
        let frame = match self.wrap {
            Some(width) => frame.max_w(width),
            None => frame.whitespace_nowrap(),
        };
        frame
            .px(PADDING_X)
            .py(PADDING_Y)
            .rounded(RADIUS_DESKTOP.xs)
            .bg(theme.surface_raise)
            .border_1()
            .border_color(theme.stroke_control)
            .shadow(vec![SHADOW_FLOAT])
            .text_step(TEXT)
            .text_color(theme.text_secondary)
            .child(self.text.clone())
    }
}

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| {
        cx.new(|_| Tooltip {
            text: text.clone(),
            wrap: None,
        })
        .into()
    }
}

pub fn long_tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| {
        cx.new(|_| Tooltip {
            text: text.clone(),
            wrap: Some(LONG_WIDTH),
        })
        .into()
    }
}
