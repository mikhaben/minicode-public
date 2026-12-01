use gpui::{
    App, ElementId, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use minicode_theme::{MiniTokens, OPACITY, RADIUS_DESKTOP, Theme};

use crate::a11y::Named;
use crate::field::{Field, FieldKind};
use crate::focus::Reachable;
use crate::icon::{HugeIcon, Icon};
use crate::input::{InputLook, TextInput};

#[derive(Clone, Debug, PartialEq)]
pub struct SecretLook {
    pub input: InputLook,
    pub toggle_size: Pixels,
    pub toggle_radius: Pixels,
    pub toggle_icon: Pixels,
    pub toggle_ink: Hsla,
    pub toggle_hover_fill: Hsla,
    pub toggle_hover_ink: Hsla,
}

impl SecretLook {
    pub fn minicode(theme: &Theme, mono_family: impl Into<SharedString>) -> Self {
        Self {
            input: InputLook {
                height: Some(px(34.)),
                radius: RADIUS_DESKTOP.md,
                fill: Some(theme.scrim),
                focus_border: Some(theme.accent.opacity(0.6)),
                padding_left: px(11.),
                padding_right: px(4.),
                gap: px(10.),
                font: Some(mono_family.into()),
                disabled_opacity: 0.55,
                ..InputLook::minicode(theme)
            },
            toggle_size: px(24.),
            toggle_radius: RADIUS_DESKTOP.sm,
            toggle_icon: px(14.),
            toggle_ink: theme.text_tertiary,
            toggle_hover_fill: theme.fill_control,
            toggle_hover_ink: theme.text,
        }
    }

    pub fn minibot(tokens: &MiniTokens) -> Self {
        Self {
            input: InputLook {
                height: Some(px(54.)),
                focus_border: Some(tokens.accent),
                padding_left: px(16.),
                padding_right: px(9.),
                gap: px(11.),
                font: Some(tokens.font_ui.into()),
                disabled_opacity: 0.55,
                ..InputLook::minibot(tokens)
            },
            toggle_size: px(36.),
            toggle_radius: px(999.),
            toggle_icon: px(19.),
            toggle_ink: tokens.ink3,
            toggle_hover_fill: tokens.sunk2,
            toggle_hover_ink: tokens.ink,
        }
    }
}

pub fn secret_field(cx: &mut gpui::Context<Field>) -> Field {
    let mut field = Field::new(FieldKind::SingleLine, cx);
    field.set_masked(true, cx);
    field
}

#[derive(IntoElement)]
pub struct SecretField {
    id: ElementId,
    field: Entity<Field>,
    noun: SharedString,
    invalid: bool,
    disabled: bool,
    look: SecretLook,
}

impl SecretField {
    pub fn new(
        id: impl Into<ElementId>,
        field: Entity<Field>,
        noun: impl Into<SharedString>,
        look: SecretLook,
    ) -> Self {
        Self {
            id: id.into(),
            field,
            noun: noun.into(),
            invalid: false,
            disabled: false,
            look,
        }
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

impl RenderOnce for SecretField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = self.look;
        let id = self.id;
        let shown = !self.field.read(cx).is_masked();
        let field = self.field.clone();
        let focus_ring = look.input.focus_border.unwrap_or(look.input.ink);
        let (hover_fill, hover_ink) = (look.toggle_hover_fill, look.toggle_hover_ink);
        let group = SharedString::from(format!("{id}-reveal-group"));
        let toggle = div()
            .id(SharedString::from(format!("{id}-reveal")))
            .debug_selector(|| format!("{id}-reveal"))
            .named(
                Role::Button,
                SharedString::from(format!(
                    "{} {}",
                    if shown { "Hide" } else { "Show" },
                    self.noun
                )),
            )
            .aria_toggled(if shown {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .when(!self.disabled, |toggle| {
                toggle.reachable(gpui::Outline {
                    width: crate::focus::RING_WIDTH,
                    offset: px(0.),
                    color: focus_ring,
                })
            })
            .flex_none()
            .size(look.toggle_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(look.toggle_radius)
            .group(group.clone())
            .child(
                Icon::new(
                    if shown {
                        HugeIcon::EyeOff
                    } else {
                        HugeIcon::Eye
                    },
                    look.toggle_icon,
                    look.toggle_ink,
                )
                .group_hover_color(group, hover_ink),
            )
            .map(|toggle| {
                if self.disabled {
                    toggle.opacity(OPACITY.disabled)
                } else {
                    toggle
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover_fill))
                        .on_click(move |_, _, cx| {
                            field.update(cx, |field, cx| {
                                let masked = field.is_masked();
                                field.set_masked(!masked, cx);
                            })
                        })
                }
            });
        TextInput::new(id, self.field, look.input)
            .invalid(self.invalid)
            .disabled(self.disabled)
            .trailing(toggle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, Context, Focusable, Render, TestAppContext};

    struct Host(Entity<Field>);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let look = minicode_theme::derive_theme(&minicode_theme::DEFAULT_APPEARANCE);
            div()
                .w(px(300.))
                .on_key_down(crate::focus::traverse)
                .child(SecretField::new(
                    "secret",
                    self.0.clone(),
                    "password",
                    SecretLook::minicode(&look, ""),
                ))
        }
    }

    #[gpui::test]
    fn tab_reaches_the_secret_eye_and_enter_shows_and_hides_without_changing_text(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::field::bind_keys(cx);
            let theme = minicode_theme::derive_theme(&minicode_theme::DEFAULT_APPEARANCE);
            cx.set_global(crate::field::FieldColors {
                placeholder: theme.text_faint,
                selection: theme.accent_soft,
                caret: theme.text,
            });
        });
        let field = cx.new(secret_field);
        field.update(cx, |field, cx| field.set_text("synthetic-password", cx));
        let (_, cx) = cx.add_window_view(|window, _| {
            window.activate_window();
            Host(field.clone())
        });
        cx.update(|window, cx| field.focus_handle(cx).focus(window, cx));
        cx.simulate_a11y_activation();
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        let focused = cx.update(|window, _| {
            crate::a11y::Tree::read(window)
                .expect("the rendered secret field has an accessibility tree")
                .focused()
                .map(|control| control.name)
        });
        assert_eq!(focused.as_deref(), Some("Show password"));
        for masked in [false, true] {
            cx.simulate_keystrokes("enter");
            cx.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse("enter").expect("Enter is a valid key"),
            });
            cx.run_until_parked();
            field.read_with(cx, |field, _| {
                assert_eq!(field.is_masked(), masked);
                assert_eq!(field.text(), "synthetic-password");
            });
        }
    }
}
