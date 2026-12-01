use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, BoxShadow, DispatchPhase, Hsla, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Role,
    SharedString, Styled, Window, canvas, div, linear_color_stop, linear_gradient, prelude::*, px,
    relative,
};

use crate::a11y::Named;
use crate::focus::{ButtonFocus, TracksButton};

pub const EFFORT_RAIL: &str = "composer-effort-rail";
pub const EFFORT_THUMB: &str = "composer-effort-thumb";
pub const EFFORT_FILL: &str = "composer-effort-fill";
const RAIL_HEIGHT: f32 = 32.;
const BORDER: f32 = 1.;
const INNER: f32 = RAIL_HEIGHT - 2. * BORDER;
const INSET: f32 = INNER / 2.;
const DOT: f32 = 4.;
const THUMB: f32 = 24.;
const GLOW_ANGLE: f32 = 90.;

#[derive(Clone, Debug, PartialEq)]
pub struct EffortRailLook {
    pub start: Hsla,
    pub end: Hsla,
    pub thumb: Hsla,
    pub reached: Hsla,
    pub ahead: Hsla,
    pub track: Hsla,
    pub border: Hsla,
    pub ring: Hsla,
    pub shadow: Vec<BoxShadow>,
}

pub fn level_at(x: Pixels, track: Bounds<Pixels>, levels: usize) -> usize {
    if levels < 2 {
        return 0;
    }
    let travel = (track.size.width - px(2. * INSET)).max(px(1.));
    let along = ((x - track.left() - px(INSET)) / travel).clamp(0., 1.);
    (along * (levels - 1) as f32).round() as usize
}

type Change = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(Clone)]
struct RailState {
    focus: ButtonFocus,
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: Rc<Cell<bool>>,
}

#[derive(IntoElement)]
pub struct EffortRail {
    levels: usize,
    index: usize,
    label: SharedString,
    look: EffortRailLook,
    on_change: Change,
}

impl EffortRail {
    pub fn new(
        levels: usize,
        index: usize,
        label: impl Into<SharedString>,
        look: EffortRailLook,
        on_change: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            levels,
            index: index.min(levels.saturating_sub(1)),
            label: label.into(),
            look,
            on_change: Rc::new(on_change),
        }
    }
}

impl RenderOnce for EffortRail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window
            .use_keyed_state(EFFORT_RAIL, cx, |_, cx| RailState {
                focus: ButtonFocus::new(cx),
                track: Rc::new(Cell::new(None)),
                dragging: Rc::new(Cell::new(false)),
            })
            .read(cx)
            .clone();
        let look = self.look;
        let (levels, index) = (self.levels, self.index);
        let at = if levels > 1 {
            index as f32 / (levels - 1) as f32
        } else {
            0.
        };
        let ring = state
            .focus
            .is_focus_visible(window)
            .then(|| crate::focus::ring(px(THUMB / 2.), px(2.), look.ring));
        let probe = {
            let slot = state.track.clone();
            let dragging = state.dragging.clone();
            let change = self.on_change.clone();
            canvas(
                move |bounds, _, _| slot.set(Some(bounds)),
                move |bounds, _, window, _| {
                    if !dragging.get() {
                        return;
                    }
                    let moving = dragging.clone();
                    let change = change.clone();
                    let last = Rc::new(Cell::new(index));
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || !moving.get() {
                            return;
                        }
                        let next = level_at(event.position.x, bounds, levels);
                        if next != last.get() {
                            last.set(next);
                            change(next, window, cx);
                        }
                    });
                    let released = dragging.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                        if phase == DispatchPhase::Capture {
                            released.set(false);
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        };
        let dots = (0..levels).map(|level| {
            let spot = if levels > 1 {
                level as f32 / (levels - 1) as f32
            } else {
                0.
            };
            div()
                .absolute()
                .top(px((INNER - DOT) / 2.))
                .left(relative(spot))
                .ml(px(-DOT / 2.))
                .size(px(DOT))
                .rounded_full()
                .bg(if level <= index {
                    look.reached
                } else {
                    look.ahead
                })
        });
        let travel = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(INSET))
            .right(px(INSET))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative(at))
                    .child(
                        div()
                            .debug_selector(|| EFFORT_FILL.to_owned())
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(-INSET))
                            .right(px(-INSET))
                            .rounded_full()
                            .bg(linear_gradient(
                                GLOW_ANGLE,
                                linear_color_stop(look.start, 0.),
                                linear_color_stop(look.end, 1.),
                            )),
                    ),
            )
            .children(dots)
            .child(
                div()
                    .debug_selector(|| EFFORT_THUMB.to_owned())
                    .absolute()
                    .top(px((INNER - THUMB) / 2.))
                    .left(relative(at))
                    .ml(px(-THUMB / 2.))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(look.thumb)
                    .shadow(look.shadow.clone())
                    .children(ring),
            );
        let change = self.on_change.clone();
        let keys = self.on_change;
        let slot = state.track.clone();
        let dragging = state.dragging.clone();
        let focus = state.focus.clone();
        div()
            .id(EFFORT_RAIL)
            .debug_selector(|| EFFORT_RAIL.to_owned())
            .named(Role::Slider, self.label)
            .track_div_stop(&state.focus)
            .relative()
            .h(px(RAIL_HEIGHT))
            .w_full()
            .rounded_full()
            .bg(look.track)
            .border(px(BORDER))
            .border_color(look.border)
            .cursor_pointer()
            .child(probe)
            .child(travel)
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    focus.focus(window, cx);
                    let Some(bounds) = slot.get() else {
                        return;
                    };
                    dragging.set(true);
                    let next = level_at(event.position.x, bounds, levels);
                    if next != index {
                        change(next, window, cx);
                    }
                    cx.stop_propagation();
                },
            )
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => index.checked_sub(1),
                    "right" | "up" => (index + 1 < levels).then_some(index + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(next) = next {
                    keys(next, window, cx);
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn a_press_picks_the_nearest_dot_between_the_rails_rounded_ends() {
        let track = Bounds::new(point(px(100.), px(0.)), size(px(232.), px(32.)));
        assert_eq!(level_at(px(100.), track, 5), 0);
        assert_eq!(level_at(px(116.), track, 5), 0);
        assert_eq!(level_at(px(216.), track, 5), 2);
        assert_eq!(level_at(px(316.), track, 5), 4);
        assert_eq!(level_at(px(400.), track, 5), 4);
        assert_eq!(level_at(px(200.), track, 1), 0);
    }
}
