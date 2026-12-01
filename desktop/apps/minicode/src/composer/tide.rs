use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, DragMoveEvent, Entity, ExternalPaths,
    HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, MouseMoveEvent, Pixels, Point,
    SharedString, Styled, WeakEntity, Window, canvas,
};
use minicode_connection::machines::MachineId;
use minicode_theme::MOTION;
use minicode_ui::draft_files::{self, DraftFile};
use minicode_ui::motion::{self, CubicBezier, Still};
use minicode_ui::transition::ease;

use super::Composer;
use crate::composer_files;
use crate::files::row_drag::DraggedFile;
use crate::question_form::QuestionForm;

mod look;
#[cfg(test)]
mod tests;

const RISE: Duration = Duration::from_millis(460);
const HORIZON_DELAY: Duration = Duration::from_millis(60);
const HORIZON_OPEN: Duration = Duration::from_millis(620);
const DOCK_AWAY: Duration = MOTION.base;
const DOCK_AWAY_DROP: f32 = 10.;
const FLASH: Duration = Duration::from_millis(520);
const GULP: Duration = Duration::from_millis(440);
const GULP_PEAK: f32 = 1.16;
const GULP_AT: f32 = 0.4;
const RISE_FROM: f32 = 0.55;
const CROSSFADE: Duration = Duration::from_millis(120);
const OVERSHOOT: CubicBezier = ease::of([0.34, 1.4, 0.64, 1.]);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Up {
        since: Instant,
        armed: Option<Instant>,
    },
    Down {
        since: Instant,
        dropped: bool,
        from: Frame,
    },
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Idle,
    Risen,
    Armed,
    Sinking { dropped: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Payload {
    pub count: usize,
    pub single: Option<SharedString>,
    pub refused: Option<(SharedString, u64)>,
}

impl Payload {
    fn of_files(files: &[DraftFile], dragged: usize, local: bool) -> Payload {
        let count = if files.is_empty() {
            dragged
        } else {
            files.len()
        };
        Payload {
            count,
            single: (files.len() == 1).then(|| files[0].name.clone().into()),
            refused: draft_files::refused(files, local)
                .map(|file| (file.name.clone().into(), file.size)),
        }
    }

    fn of_row(file: &DraggedFile) -> Payload {
        Payload {
            count: 1,
            single: Some(file.name.clone().into()),
            refused: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Tide {
    phase: Phase,
    pane: Option<Bounds<Pixels>>,
    payload: Payload,
    pending: Option<(Point<Pixels>, Bounds<Pixels>)>,
    staged: Option<Payload>,
    drawn: Option<Frame>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pace {
    Full,
    Reduced,
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fade {
    pub opacity: f32,
    pub lower: f32,
}

impl Fade {
    const SHOWN: Fade = Fade {
        opacity: 1.,
        lower: 0.,
    };

    pub(crate) fn apply(self, element: gpui::Div) -> gpui::Div {
        use gpui::Styled;
        element
            .relative()
            .top(gpui::px(self.lower))
            .opacity(self.opacity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub dock: Fade,
    pub opacity: f32,
    pub sink: f32,
    pub horizon: f32,
    pub flash: f32,
    pub gulp: f32,
    pub armed: bool,
    pub moving: bool,
}

impl Frame {
    fn risen(armed: bool) -> Frame {
        Frame {
            dock: Fade {
                opacity: 0.,
                lower: DOCK_AWAY_DROP,
            },
            opacity: 1.,
            sink: 0.,
            horizon: 1.,
            flash: 0.,
            gulp: 1.,
            armed,
            moving: false,
        }
    }
}

fn share(elapsed: Duration, length: Duration) -> f32 {
    if length.is_zero() {
        return 1.;
    }
    (elapsed.as_secs_f32() / length.as_secs_f32()).clamp(0., 1.)
}

fn after(elapsed: Duration, delay: Duration) -> Duration {
    elapsed.saturating_sub(delay)
}

fn gulp(elapsed: Duration) -> f32 {
    let t = share(elapsed, GULP);
    if t >= 1. {
        1.
    } else if t < GULP_AT {
        1. + (GULP_PEAK - 1.) * OVERSHOOT.at(t / GULP_AT)
    } else {
        GULP_PEAK - (GULP_PEAK - 1.) * OVERSHOOT.at((t - GULP_AT) / (1. - GULP_AT))
    }
}

impl Tide {
    fn dismiss(&mut self, now: Instant, dropped: bool) {
        self.phase = Phase::Down {
            since: now,
            dropped,
            from: self
                .drawn
                .unwrap_or_else(|| rising(Duration::ZERO, None, Pace::Full)),
        };
    }

    #[cfg(test)]
    pub(crate) fn stage(&self) -> Stage {
        match self.phase {
            Phase::Idle => Stage::Idle,
            Phase::Up { armed: None, .. } => Stage::Risen,
            Phase::Up { armed: Some(_), .. } => Stage::Armed,
            Phase::Down { dropped, .. } => Stage::Sinking { dropped },
        }
    }

    fn track(
        &mut self,
        over: bool,
        armed: bool,
        pane: Bounds<Pixels>,
        now: Instant,
        payload: impl FnOnce() -> Payload,
    ) -> bool {
        self.pane = Some(pane);
        match self.phase {
            Phase::Up {
                since,
                armed: was_armed,
            } if over => {
                if was_armed.is_some() == armed {
                    return false;
                }
                self.phase = Phase::Up {
                    since,
                    armed: armed.then_some(now),
                };
            }
            Phase::Up { .. } => {
                self.dismiss(now, false);
            }
            Phase::Idle | Phase::Down { .. } if over => {
                self.payload = payload();
                self.drawn = None;
                self.phase = Phase::Up {
                    since: now,
                    armed: armed.then_some(now),
                };
            }
            Phase::Idle | Phase::Down { .. } => return false,
        }
        true
    }

    fn drop_at(&mut self, at: Point<Pixels>, now: Instant) -> bool {
        match self.phase {
            Phase::Idle => true,
            Phase::Up { .. } => {
                let armed = self
                    .pane
                    .is_some_and(|pane| pane.contains(&at) && at.y >= horizon(pane));
                self.dismiss(now, armed && self.payload.refused.is_none());
                armed
            }
            Phase::Down { .. } => false,
        }
    }

    pub(crate) fn cancel(&mut self, now: Instant) -> bool {
        if !matches!(self.phase, Phase::Up { .. }) {
            return false;
        }
        self.dismiss(now, false);
        true
    }

    pub(crate) fn layer_height(&self) -> Pixels {
        self.layer_size().height
    }

    pub(crate) fn layer_size(&self) -> gpui::Size<Pixels> {
        self.pane.map_or_else(gpui::Size::default, |pane| {
            gpui::size(pane.size.width, pane.size.height / 2.)
        })
    }

    pub(crate) fn frame(&mut self, now: Instant, pace: Pace) -> Option<Frame> {
        let frame = match self.phase {
            Phase::Idle => None,
            Phase::Up { since, armed } => Some(rising(
                now.saturating_duration_since(since),
                armed.map(|armed| (now.saturating_duration_since(armed), armed > since)),
                pace,
            )),
            Phase::Down { since, from, .. } => {
                let frame = sinking(now.saturating_duration_since(since), from, pace);
                if frame.is_none() {
                    self.phase = Phase::Idle;
                }
                frame
            }
        };
        self.drawn = frame;
        frame
    }
}

fn horizon(pane: Bounds<Pixels>) -> Pixels {
    pane.center().y
}

fn rising(elapsed: Duration, armed: Option<(Duration, bool)>, pace: Pace) -> Frame {
    let mut frame = Frame::risen(armed.is_some());
    match pace {
        Pace::Settled => {}
        Pace::Reduced => {
            let shown = share(elapsed, CROSSFADE);
            frame.opacity = shown;
            frame.dock = Fade {
                opacity: 1. - shown,
                lower: 0.,
            };
            frame.moving = shown < 1.;
        }
        Pace::Full => {
            let risen = ease::THEME.at(share(elapsed, RISE));
            let away = ease::THEME.at(share(elapsed, DOCK_AWAY));
            frame.opacity = risen;
            frame.sink = RISE_FROM * (1. - risen);
            frame.horizon = ease::THEME.at(share(after(elapsed, HORIZON_DELAY), HORIZON_OPEN));
            frame.dock = Fade {
                opacity: 1. - away,
                lower: DOCK_AWAY_DROP * away,
            };
            frame.moving = elapsed < HORIZON_DELAY + HORIZON_OPEN;
            if let Some((armed, crossed)) = armed {
                frame.gulp = gulp(armed);
                if crossed {
                    frame.flash = 1. - ease::THEME.at(share(armed, FLASH));
                }
                frame.moving |= armed < FLASH.max(GULP);
            }
        }
    }
    frame
}

fn sinking(elapsed: Duration, from: Frame, pace: Pace) -> Option<Frame> {
    match pace {
        Pace::Settled => None,
        Pace::Reduced => {
            if elapsed >= CROSSFADE {
                return None;
            }
            let gone = share(elapsed, CROSSFADE);
            Some(Frame {
                opacity: from.opacity * (1. - gone),
                dock: Fade {
                    opacity: from.dock.opacity + (1. - from.dock.opacity) * gone,
                    lower: 0.,
                },
                moving: true,
                ..from
            })
        }
        Pace::Full => {
            if elapsed >= RISE {
                return None;
            }
            let gone = ease::THEME.at(share(elapsed, RISE));
            let back = ease::THEME.at(share(elapsed, DOCK_AWAY));
            Some(Frame {
                opacity: from.opacity * (1. - gone),
                sink: from.sink + (RISE_FROM - from.sink) * gone,
                horizon: from.horizon * (1. - gone),
                dock: Fade {
                    opacity: from.dock.opacity + (1. - from.dock.opacity) * back,
                    lower: from.dock.lower * (1. - back),
                },
                moving: true,
                ..from
            })
        }
    }
}

pub(crate) trait TideHost: 'static + Sized {
    fn tide(&mut self) -> &mut Tide;
    fn tide_composer(&self) -> &Entity<Composer>;

    fn tide_answer(&self, _: &App) -> Option<Entity<QuestionForm>> {
        None
    }
}

impl Composer {
    pub(crate) fn hand_drops_to_tide(&mut self) {
        self.tide_hosted = true;
    }

    fn takes_tide(&self, cx: &App) -> bool {
        !self.actions_locked()
            && self.in_composer_queue_input(cx).is_none()
            && !self.queued_editing(cx)
    }

    fn local(&self) -> bool {
        self.machine.id == MachineId::local()
    }
}

fn seen<V: TideHost>(
    view: &mut V,
    at: Point<Pixels>,
    pane: Bounds<Pixels>,
    payload: impl FnOnce(&Composer, &App) -> Payload,
    cx: &mut Context<V>,
) {
    let composer = view.tide_composer().clone();
    let app: &App = cx;
    let tide = view.tide();
    if tide.staged.is_none() {
        tide.staged = Some(payload(composer.read(app), app));
    }
    tide.pending = Some((at, pane));
}

fn hovered<V: TideHost>(view: &mut V, hovered: bool, cx: &mut Context<V>) {
    let Some((at, pane)) = view.tide().pending.take() else {
        return;
    };
    let now = cx.background_executor().now();
    let composer = view.tide_composer().clone();
    let over = hovered && pane.contains(&at) && composer.read(cx).takes_tide(cx);
    let armed = over && at.y >= horizon(pane);
    let tide = view.tide();
    let staged = tide.staged.clone().unwrap_or_default();
    if tide.track(over, armed, pane, now, || staged) {
        cx.notify();
    }
}

fn hover_watch<V: TideHost>(view: WeakEntity<V>) -> AnyElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let over = hitbox.is_hovered(window);
                let _ = view.update(cx, |view, cx| hovered(view, over, cx));
            });
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

fn dropped<V: TideHost>(
    view: &mut V,
    at: Point<Pixels>,
    to_composer: impl FnOnce(&mut Composer, &mut Context<Composer>),
    to_answer: impl FnOnce(&mut QuestionForm, &mut Context<QuestionForm>),
    cx: &mut Context<V>,
) {
    let now = cx.background_executor().now();
    if view.tide().drop_at(at, now) {
        match view.tide_answer(cx) {
            Some(answer) => answer.update(cx, to_answer),
            None => view.tide_composer().clone().update(cx, to_composer),
        }
    }
    cx.notify();
}

pub(crate) fn host<V: TideHost, E: InteractiveElement>(pane: E, cx: &mut Context<V>) -> E {
    pane.group(composer_files::SESSION_DROP)
        .on_drag_move(cx.listener(
            |view: &mut V, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                seen(
                    view,
                    event.event.position,
                    event.bounds,
                    |composer, cx| {
                        let paths = event.drag(cx);
                        Payload::of_files(
                            &composer_files::dropped_files(paths),
                            paths.paths().len(),
                            composer.local(),
                        )
                    },
                    cx,
                );
            },
        ))
        .on_drag_move(
            cx.listener(|view: &mut V, event: &DragMoveEvent<DraggedFile>, _, cx| {
                seen(
                    view,
                    event.event.position,
                    event.bounds,
                    |_, cx| Payload::of_row(event.drag(cx)),
                    cx,
                );
            }),
        )
        .on_drop(
            cx.listener(|view: &mut V, paths: &ExternalPaths, window, cx| {
                dropped(
                    view,
                    window.mouse_position(),
                    |composer, cx| composer.drop_paths(paths, cx),
                    |answer, cx| answer.drop_paths(paths, cx),
                    cx,
                );
            }),
        )
        .on_drop(cx.listener(|view: &mut V, file: &DraggedFile, window, cx| {
            dropped(
                view,
                window.mouse_position(),
                |composer, cx| composer.drop_row(file, cx),
                |answer, cx| answer.drop_row(file, cx),
                cx,
            );
        }))
        .capture_key_down(
            cx.listener(|view: &mut V, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "escape" || !matches!(view.tide().phase, Phase::Up { .. })
                {
                    return;
                }
                cx.stop_active_drag(window);
                let now = cx.background_executor().now();
                view.tide().cancel(now);
                cx.stop_propagation();
                cx.notify();
            }),
        )
}

pub(crate) struct Drawn {
    pub dock: Fade,
    pub hover: AnyElement,
    pub layer: Option<AnyElement>,
}

pub(crate) fn draw<V: TideHost>(host: &mut V, window: &mut Window, cx: &mut Context<V>) -> Drawn {
    let now = cx.background_executor().now();
    if !cx.has_active_drag() {
        let tide = host.tide();
        tide.cancel(now);
        tide.pending = None;
        tide.staged = None;
    }
    let hover = hover_watch(cx.entity().downgrade());
    let pace = match motion::still(cx) {
        None => Pace::Full,
        Some(Still::Reduced) => Pace::Reduced,
        Some(Still::Capture) => Pace::Settled,
    };
    let tide = host.tide();
    let Some(frame) = tide.frame(now, pace) else {
        return Drawn {
            dock: Fade::SHOWN,
            hover,
            layer: None,
        };
    };
    if frame.moving {
        window.request_animation_frame();
    }
    let theme = *minicode_ui::theme(cx);
    Drawn {
        dock: frame.dock,
        hover,
        layer: Some(look::layer(&theme, &frame, tide)),
    }
}
