use crate::focus::TracksButton;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ContentMask, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Role, SharedString, Size, StatefulInteractiveElement,
    Styled, Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::a11y::Named;
use crate::backdrop::{Backdrop, backdrop};
use crate::focus;
use crate::modal::{Modal, Motion, Phase, modal};
use crate::photos::Decoded;
use crate::tooltip::tooltip;
use crate::{Icon, LucideIcon};

const CLOSE_GROUP: &str = "viewer-close";
const CHECKER_SQUARE: f32 = 8.;

#[derive(Clone, Debug, PartialEq)]
pub struct ViewerLook {
    pub canvas: Hsla,
    pub checker: [Hsla; 2],
    pub scrim: Hsla,
    pub ease: [f32; 4],
    pub motion: Motion,
    pub blur: Option<Backdrop>,
    pub label_prefix: SharedString,
    pub radius: Pixels,
    pub shadow: Vec<BoxShadow>,
    pub close_fill: Hsla,
    pub close_hover: Hsla,
    pub close_ink: Hsla,
    pub close_hover_ink: Hsla,
    pub close_border: Option<Hsla>,
    pub close_shadow: Vec<BoxShadow>,
    pub close_blur: Option<Backdrop>,
    pub close_ring: Option<Hsla>,
    pub close_label: SharedString,
    pub close_tooltip: Option<SharedString>,
    pub padding: Pixels,
    pub close: Pixels,
    pub close_inset: Pixels,
    pub close_icon: Pixels,
}

#[derive(Clone)]
struct CloseState {
    focus: focus::ButtonFocus,
    focused: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
}

#[derive(Clone, Debug)]
pub struct Viewing {
    pub image: Decoded,
    pub name: String,
    pub phase: Phase,
    pub since: Instant,
}

pub fn fitted(width: f32, height: f32, viewport: Size<Pixels>, padding: Pixels) -> Size<Pixels> {
    let room_w = (viewport.width - padding * 2.).as_f32().max(0.);
    let room_h = (viewport.height - padding * 2.).as_f32().max(0.);
    let scale = (room_w / width.max(1.))
        .min(room_h / height.max(1.))
        .min(1.);
    size(px(width * scale), px(height * scale))
}

fn checkerboard(colors: [Hsla; 2], radius: Pixels) -> impl IntoElement {
    div()
        .debug_selector(|| "viewer-checkerboard".into())
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    window.paint_quad(fill(bounds, colors[0]).corner_radii(radius));
                    let columns = (bounds.size.width.as_f32() / CHECKER_SQUARE).ceil() as usize;
                    let rows = (bounds.size.height.as_f32() / CHECKER_SQUARE).ceil() as usize;
                    for row in 0..rows {
                        for column in 0..columns {
                            if (row + column) % 2 == 0 {
                                continue;
                            }
                            let origin = bounds.origin
                                + point(
                                    px(column as f32 * CHECKER_SQUARE),
                                    px(row as f32 * CHECKER_SQUARE),
                                );
                            let cell =
                                Bounds::new(origin, size(px(CHECKER_SQUARE), px(CHECKER_SQUARE)))
                                    .intersect(&bounds);
                            let corner = (cell.left() < bounds.left() + radius
                                || cell.right() > bounds.right() - radius)
                                && (cell.top() < bounds.top() + radius
                                    || cell.bottom() > bounds.bottom() - radius);
                            if corner {
                                window.with_content_mask(
                                    Some(ContentMask { bounds: cell }),
                                    |window| {
                                        window.paint_quad(
                                            fill(bounds, colors[1]).corner_radii(radius),
                                        );
                                    },
                                );
                            } else {
                                window.paint_quad(fill(cell, colors[1]));
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
}

pub fn viewer(
    look: &ViewerLook,
    window: &mut Window,
    cx: &mut App,
    viewing: &Viewing,
    focus: &crate::modal::ModalFocus,
    close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let shown = fitted(
        viewing.image.width,
        viewing.image.height,
        window.viewport_size(),
        look.padding,
    );
    let state = window
        .use_keyed_state("viewer-close-state", cx, |_, cx| CloseState {
            focus: focus::ButtonFocus::new(cx),
            focused: Rc::new(Cell::new(false)),
            hovered: Rc::new(Cell::new(false)),
        })
        .read(cx)
        .clone();
    if look.close_ring.is_some() && !state.focused.replace(true) {
        state.focus.focus(window, cx);
    }
    let fill = if state.hovered.get() {
        look.close_hover
    } else {
        look.close_fill
    };
    let line = look.close_border.map(|line| (line, px(1.)));
    let inner_radius = look.close / 2. - line.map_or(px(0.), |(_, width)| width);
    let ring = look
        .close_ring
        .filter(|_| state.focus.is_focus_visible(window))
        .map(|color| focus::ring(inner_radius, line.map_or(px(0.), |(_, width)| width), color));
    let hovered = state.hovered.clone();
    let button_close = close.clone();
    let content = div()
        .id("viewer")
        .named(
            Role::Dialog,
            SharedString::from(format!("{}{}", look.label_prefix, viewing.name)),
        )
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .p(look.padding)
        .bg(look.canvas)
        .child(
            div()
                .relative()
                .flex_none()
                .w(shown.width)
                .h(shown.height)
                .rounded(look.radius)
                .shadow(look.shadow.clone())
                .child(checkerboard(look.checker, look.radius))
                .child(
                    crate::photos::decoded_img(viewing.image.image.clone())
                        .debug_selector(|| "viewer-image".into())
                        .size_full()
                        .rounded(look.radius),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
        )
        .child(
            div()
                .id("viewer-close")
                .named(Role::Button, look.close_label.clone())
                .debug_selector(|| "viewer-close".into())
                .when(look.close_ring.is_some(), |button| {
                    button.track_button(&state.focus)
                })
                .absolute()
                .top(look.close_inset)
                .right(look.close_inset)
                .size(look.close)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .when_some(line, |button, (line, width)| {
                    button.border(width).border_color(line)
                })
                .shadow(look.close_shadow.clone())
                .map(|button| match look.close_blur {
                    Some(blur) => button.child(backdrop(blur, fill, inner_radius)),
                    None => button.bg(fill),
                })
                .group(CLOSE_GROUP)
                .on_hover(move |over, window, _| {
                    if hovered.replace(*over) != *over {
                        window.refresh();
                    }
                })
                .when_some(look.close_tooltip.clone(), |button, text| {
                    button.tooltip(tooltip(text))
                })
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| button_close(window, cx))
                .child(
                    Icon::new(LucideIcon::X, look.close_icon, look.close_ink)
                        .group_hover_color(CLOSE_GROUP, look.close_hover_ink),
                )
                .children(ring),
        );
    modal(
        window,
        cx,
        Modal {
            id: "viewer".into(),
            scrim: look.scrim,
            ease: look.ease,
            motion: look.motion,
            blur: look.blur,
            phase: viewing.phase,
            opening: 0,
        },
        focus,
        content,
        close,
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{px, size};

    use super::fitted;

    const PADDING: f32 = 48.;

    #[test]
    fn a_photo_fits_inside_48_points_of_padding_and_never_grows() {
        let window = size(px(1440.), px(900.));
        assert_eq!(
            fitted(840., 300., window, px(PADDING)),
            size(px(840.), px(300.))
        );
        assert_eq!(
            fitted(2688., 1608., window, px(PADDING)),
            size(px(1344.), px(804.))
        );
        assert_eq!(
            fitted(400., 4000., window, px(PADDING)),
            size(px(80.4), px(804.))
        );
    }
}
