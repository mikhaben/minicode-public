use gpui::{
    AnyElement, App, ElementId, Entity, Focusable, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use minicode_theme::{MiniTokens, OPACITY, RADIUS_DESKTOP, Theme};

use crate::field::Field;
use crate::icon::{Glyph, Icon};
use crate::type_scale::{PX_12, PX_15, TextStep, TypeScaled};

#[derive(Clone, Debug, PartialEq)]
pub struct InputLook {
    pub height: Option<Pixels>,
    pub radius: Pixels,
    pub fill: Option<Hsla>,
    pub border: Option<Hsla>,
    pub focus_border: Option<Hsla>,
    pub invalid_border: Hsla,
    pub padding_left: Pixels,
    pub padding_right: Pixels,
    pub padding_y: Pixels,
    pub gap: Pixels,
    pub text_size: TextStep,
    pub font: Option<SharedString>,
    pub ink: Hsla,
    pub muted: Hsla,
    pub icon: Pixels,
    pub disabled_opacity: f32,
}

impl InputLook {
    pub fn minicode(theme: &Theme) -> Self {
        Self {
            height: Some(px(28.)),
            radius: RADIUS_DESKTOP.sm,
            fill: None,
            border: Some(theme.stroke_control),
            focus_border: Some(theme.stroke_strong),
            invalid_border: theme.failed.opacity(0.6),
            padding_left: px(8.),
            padding_right: px(8.),
            padding_y: px(0.),
            gap: px(8.),
            text_size: PX_12,
            font: None,
            ink: theme.text,
            muted: theme.text_tertiary,
            icon: px(14.),
            disabled_opacity: OPACITY.disabled,
        }
    }

    pub fn minibot(tokens: &MiniTokens) -> Self {
        Self {
            height: Some(px(44.)),
            radius: tokens.r,
            fill: Some(tokens.sunk),
            border: None,
            focus_border: None,
            invalid_border: tokens.attn,
            padding_left: px(14.),
            padding_right: px(14.),
            padding_y: px(0.),
            gap: px(10.),
            text_size: PX_15,
            font: None,
            ink: tokens.ink,
            muted: tokens.ink3,
            icon: px(16.),
            disabled_opacity: OPACITY.disabled,
        }
    }

    pub fn padded(self, padding_x: Pixels, padding_y: Pixels) -> Self {
        Self {
            height: None,
            padding_left: padding_x,
            padding_right: padding_x,
            padding_y,
            ..self
        }
    }

    pub fn height(self, height: Pixels) -> Self {
        Self {
            height: Some(height),
            ..self
        }
    }

    pub fn padding_x(self, padding: Pixels) -> Self {
        Self {
            padding_left: padding,
            padding_right: padding,
            ..self
        }
    }

    pub fn radius(self, radius: Pixels) -> Self {
        Self { radius, ..self }
    }

    pub fn fill(self, fill: Hsla) -> Self {
        Self {
            fill: Some(fill),
            ..self
        }
    }

    pub fn text(self, text_size: TextStep) -> Self {
        Self { text_size, ..self }
    }
}

#[derive(IntoElement)]
pub struct TextInput {
    id: ElementId,
    field: Entity<Field>,
    look: InputLook,
    width: Option<Pixels>,
    min_height: Option<Pixels>,
    max_height: Option<Pixels>,
    icon: Option<Glyph>,
    suffix: Option<SharedString>,
    trailing: Option<AnyElement>,
    invalid: bool,
    disabled: bool,
}

impl TextInput {
    pub fn new(id: impl Into<ElementId>, field: Entity<Field>, look: InputLook) -> Self {
        Self {
            id: id.into(),
            field,
            look,
            width: None,
            min_height: None,
            max_height: None,
            icon: None,
            suffix: None,
            trailing: None,
            invalid: false,
            disabled: false,
        }
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height_range(mut self, min: Pixels, max: Pixels) -> Self {
        self.min_height = Some(min);
        self.max_height = Some(max);
        self
    }

    pub fn icon(mut self, glyph: impl Into<Glyph>) -> Self {
        self.icon = Some(glyph.into());
        self
    }

    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }

    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for TextInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = self.look;
        let focus = self.field.focus_handle(cx);
        let border = if self.invalid {
            Some(look.invalid_border)
        } else if focus.is_focused(window) {
            look.focus_border.or(look.border)
        } else {
            look.border
        };
        let id = self.id;
        let selector = id.to_string();
        div()
            .id(id)
            .debug_selector(move || selector)
            .relative()
            .flex()
            .items_center()
            .when_some(look.height, |frame, height| frame.h(height))
            .when_some(self.min_height, |frame, height| frame.min_h(height))
            .when_some(self.max_height, |frame, height| {
                frame.max_h(height).overflow_hidden()
            })
            .map(|frame| match self.width {
                Some(width) => frame.flex_none().w(width),
                None => frame.w_full(),
            })
            .gap(look.gap)
            .pl(look.padding_left)
            .pr(look.padding_right)
            .rounded(look.radius)
            .when_some(look.fill, |frame, fill| frame.bg(fill))
            .when_some(border, |frame, border| {
                frame.border_1().border_color(border)
            })
            .text_step(look.text_size)
            .text_color(look.ink)
            .when_some(look.font.clone(), |frame, font| frame.font_family(font))
            .when(self.disabled, |frame| frame.opacity(look.disabled_opacity))
            .when(!self.disabled, |frame| {
                frame
                    .cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        focus.focus(window, cx)
                    })
            })
            .when_some(self.icon, |frame, glyph| {
                frame.child(Icon::new(glyph, look.icon, look.muted))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(look.height.is_none(), |text| text.py(look.padding_y))
                    .child(self.field),
            )
            .when_some(self.suffix, |frame, suffix| {
                frame.child(div().flex_none().text_color(look.muted).child(suffix))
            })
            .children(self.trailing)
    }
}
