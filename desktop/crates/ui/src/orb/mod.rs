mod dots;
mod fit;
pub mod hold;
mod lattice;
pub(crate) mod layer;
pub mod matrix;
mod morph;
mod paint;
mod palette;
mod pen;
mod rings;
mod track;

use std::time::{Duration, Instant};

use gpui::{App, ElementId, Global, IntoElement, Pixels, RenderOnce, Styled, Window, canvas, px};

use crate::motion::{Rate, Still, looping, still};
use crate::theme;

pub use fit::{Lift, fitted_radius};
pub use layer::{Occluding, OrbLayer, layer, layer_root, occluding};
pub use morph::MORPH;
pub use paint::paint;
use paint::square;
pub use palette::Inks;
pub use pen::{Dot, IDLE_CYCLE, Ink, Nib, PenScale, Prims, Stroke, pen_scale, snap};
pub use track::{
    DONE_LOOP, HOLD, OrbTrack, RESIZE, Request, SETTLED_AGE, STILL_T, TRACKS_STARTED, Track,
};

pub const TUNED_MIN: f64 = 20.;
pub const PIXEL_MIN: f64 = 14.;
pub const DEFAULT_SIZE: f32 = 14.;
const AGENTS: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OrbFamily {
    #[default]
    Dots,
    Rings,
    Lattice,
    Matrix,
}

impl OrbFamily {
    pub const ALL: [Self; 4] = [Self::Dots, Self::Rings, Self::Lattice, Self::Matrix];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dots => "dots",
            Self::Rings => "rings",
            Self::Lattice => "lattice",
            Self::Matrix => "matrix",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|family| family.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrbState {
    Working,
    Sending,
    Background,
    Attention,
    Error,
    Done,
    Idle,
    Thinking,
    Writing,
    Reading,
    Exploring,
    Editing,
    Running,
    Web,
    Tool,
    Agents,
    Compacting,
    Question,
    Limit,
    Retry,
    Reconnect,
    Stopped,
    Interrupted,
    BackgroundCommand,
}

impl OrbState {
    pub const ALL: [Self; 24] = [
        Self::Working,
        Self::Sending,
        Self::Background,
        Self::Attention,
        Self::Error,
        Self::Done,
        Self::Idle,
        Self::Thinking,
        Self::Writing,
        Self::Reading,
        Self::Exploring,
        Self::Editing,
        Self::Running,
        Self::Web,
        Self::Tool,
        Self::Agents,
        Self::Compacting,
        Self::Question,
        Self::Limit,
        Self::Retry,
        Self::Reconnect,
        Self::Stopped,
        Self::Interrupted,
        Self::BackgroundCommand,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrbStyle(pub OrbFamily);

impl Global for OrbStyle {}

pub fn orb_family(cx: &App) -> OrbFamily {
    cx.try_global::<OrbStyle>()
        .map_or_else(OrbFamily::default, |style| style.0)
}

pub const SLOWEST_REST_UP_TO: f64 = 17.;

pub const MATRIX_RATE: Rate = Rate::Half;

pub fn resting_rate(slot: f64) -> Rate {
    if slot <= SLOWEST_REST_UP_TO {
        Rate::Low
    } else {
        Rate::Half
    }
}

pub fn nib(family: OrbFamily, state: OrbState) -> Nib {
    match (family, state) {
        (OrbFamily::Matrix, _) => Nib::Pixel,
        (OrbFamily::Dots, state) if state != OrbState::Running => Nib::Pixel,
        _ => Nib::Soft,
    }
}

pub fn tuned_size(nib: Nib, slot: f64) -> f64 {
    slot.max(match nib {
        Nib::Soft => TUNED_MIN,
        Nib::Pixel => PIXEL_MIN,
    })
}

pub fn at_row_size(slot: f64) -> bool {
    slot < TUNED_MIN
}

pub fn radius(family: OrbFamily, state: OrbState, size: f64, row: bool) -> f64 {
    if family == OrbFamily::Dots && state == OrbState::Running {
        pen_scale(family, size).radius
    } else {
        fitted_radius(family, state, size, row)
    }
}

pub fn fill_lift(family: OrbFamily, state: OrbState, slot: f64) -> Lift {
    lift(
        family,
        state,
        tuned_size(nib(family, state), slot),
        at_row_size(slot),
    )
}

fn lift(family: OrbFamily, state: OrbState, size: f64, row: bool) -> Lift {
    if family == OrbFamily::Dots && state == OrbState::Running {
        Lift {
            scale: 1.,
            shift: [0., 0.],
        }
    } else {
        fit::fill_lift(family, state, size, row)
    }
}

fn centre(out: &mut Prims, [dx, dy]: [f64; 2]) {
    for dot in &mut out.dots {
        dot.x += dx;
        dot.y += dy;
    }
    for stroke in &mut out.strokes {
        stroke.x1 += dx;
        stroke.x2 += dx;
        stroke.y1 += dy;
        stroke.y2 += dy;
    }
}

type Shape = fn(&mut pen::Pen, f64, f64);

fn shape(family: OrbFamily, state: OrbState) -> Option<Shape> {
    use OrbFamily as F;
    use OrbState as S;
    Some(match (family, state) {
        (F::Dots, S::Working | S::Thinking | S::Writing) => dots::working,
        (F::Dots, S::Sending) => dots::sending,
        (F::Dots, S::Background) => dots::background,
        (F::Dots, S::BackgroundCommand) => dots::background_command,
        (F::Dots, S::Attention) => dots::attention,
        (F::Dots, S::Error) => dots::error,
        (F::Dots, S::Done) => dots::done,
        (F::Dots, S::Idle) => dots::idle,
        (F::Dots, S::Reading) => dots::reading,
        (F::Dots, S::Exploring) => dots::exploring,
        (F::Dots, S::Editing) => dots::editing,
        (F::Dots, S::Running) => dots::running,
        (F::Dots, S::Web) => dots::web,
        (F::Dots, S::Tool) => dots::tool,
        (F::Dots, S::Agents) => dots::agents,
        (F::Dots, S::Compacting) => dots::compacting,
        (F::Dots, S::Question) => dots::question,
        (F::Dots, S::Limit) => dots::limit,
        (F::Dots, S::Retry) => dots::retry,
        (F::Dots, S::Reconnect) => dots::reconnect,
        (F::Dots, S::Stopped) => dots::stopped,
        (F::Dots, S::Interrupted) => dots::interrupted,
        (F::Rings, S::Working | S::Thinking | S::Writing) => rings::working,
        (F::Rings, S::Sending) => rings::sending,
        (F::Rings, S::Background) => rings::background,
        (F::Rings, S::BackgroundCommand) => rings::background_command,
        (F::Rings, S::Attention) => rings::attention,
        (F::Rings, S::Error) => rings::error,
        (F::Rings, S::Done) => rings::done,
        (F::Rings, S::Idle) => rings::idle,
        (F::Rings, S::Reading) => rings::reading,
        (F::Rings, S::Exploring) => rings::exploring,
        (F::Rings, S::Editing) => rings::editing,
        (F::Rings, S::Running) => rings::running,
        (F::Rings, S::Web) => rings::web,
        (F::Rings, S::Tool) => rings::tool,
        (F::Rings, S::Agents) => rings::agents,
        (F::Rings, S::Compacting) => rings::compacting,
        (F::Rings, S::Question) => rings::question,
        (F::Rings, S::Limit) => rings::limit,
        (F::Rings, S::Retry) => rings::retry,
        (F::Rings, S::Reconnect) => rings::reconnect,
        (F::Rings, S::Stopped) => rings::stopped,
        (F::Rings, S::Interrupted) => rings::interrupted,
        (F::Lattice, S::Working | S::Thinking | S::Writing) => lattice::working,
        (F::Lattice, S::Sending) => lattice::sending,
        (F::Lattice, S::Background) => lattice::background,
        (F::Lattice, S::BackgroundCommand) => lattice::background_command,
        (F::Lattice, S::Attention) => lattice::attention,
        (F::Lattice, S::Error) => lattice::error,
        (F::Lattice, S::Done) => lattice::done,
        (F::Lattice, S::Idle) => lattice::idle,
        (F::Lattice, S::Reading) => lattice::reading,
        (F::Lattice, S::Exploring) => lattice::exploring,
        (F::Lattice, S::Editing) => lattice::editing,
        (F::Lattice, S::Running) => lattice::running,
        (F::Lattice, S::Web) => lattice::web,
        (F::Lattice, S::Tool) => lattice::tool,
        (F::Lattice, S::Agents) => lattice::agents,
        (F::Lattice, S::Compacting) => lattice::compacting,
        (F::Lattice, S::Question) => lattice::question,
        (F::Lattice, S::Limit) => lattice::limit,
        (F::Lattice, S::Retry) => lattice::retry,
        (F::Lattice, S::Reconnect) => lattice::reconnect,
        (F::Lattice, S::Stopped) => lattice::stopped,
        (F::Lattice, S::Interrupted) => lattice::interrupted,
        (F::Matrix, _) => return None,
    })
}

pub fn prims(
    family: OrbFamily,
    state: OrbState,
    slot: f64,
    t: f64,
    age: f64,
    inks: &Inks,
) -> Prims {
    let mut pen = pen::Pen::new(Nib::Soft, TUNED_MIN);
    let mut out = Prims::default();
    draw_into(&mut pen, &mut out, (family, state), slot, (t, age), inks);
    out
}

fn draw_into(
    pen: &mut pen::Pen,
    out: &mut Prims,
    (family, state): (OrbFamily, OrbState),
    slot: f64,
    (t, age): (f64, f64),
    inks: &Inks,
) {
    let Some(draw) = shape(family, state) else {
        matrix::draw(state, slot, (t, age), inks, out);
        return;
    };
    let nib = nib(family, state);
    let size = tuned_size(nib, slot);
    let row = at_row_size(slot);
    pen.reset(nib, size, row);
    draw(pen, t, age);
    pen.resolve_into(
        family,
        inks.pen(state),
        radius(family, state, size, row),
        out,
    );
    let shift = lift(family, state, size, row).shift;
    if shift != [0., 0.] {
        centre(out, shift);
    }
}

struct Epoch(Instant);

impl Global for Epoch {}

fn seconds(cx: &mut App) -> f64 {
    let now = cx.background_executor().now();
    let start = match cx.try_global::<Epoch>() {
        Some(epoch) => epoch.0,
        None => {
            cx.set_global(Epoch(now));
            now
        }
    };
    (now - start).as_secs_f64()
}

fn phase_of(key: &impl std::hash::Hash) -> f64 {
    let mut hasher = std::hash::DefaultHasher::new();
    key.hash(&mut hasher);
    (std::hash::Hasher::finish(&hasher) % 1_000_000) as f64 / 1_000_000. * IDLE_CYCLE
}

#[derive(IntoElement)]
pub struct Orb {
    id: ElementId,
    state: OrbState,
    size: Pixels,
    rest: Option<Pixels>,
    family: OrbFamily,
    then_idle: bool,
    looping_done: bool,
    tinted: bool,
    track: Option<OrbTrack>,
    phase: f64,
}

impl Orb {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            phase: phase_of(&id),
            id,
            state: OrbState::Working,
            size: px(DEFAULT_SIZE),
            rest: None,
            family: OrbFamily::default(),
            then_idle: false,
            looping_done: false,
            tinted: false,
            track: None,
        }
    }

    pub fn in_step_with(mut self, key: &str) -> Self {
        self.phase = phase_of(&key);
        self
    }

    pub fn track(mut self, track: OrbTrack) -> Self {
        self.track = Some(track);
        self
    }

    pub fn state(mut self, state: OrbState) -> Self {
        self.state = state;
        self
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn rest_size(mut self, rest: Pixels) -> Self {
        self.rest = Some(rest);
        self
    }

    pub fn family(mut self, family: OrbFamily) -> Self {
        self.family = family;
        self
    }

    pub fn tinted(mut self, tinted: bool) -> Self {
        self.tinted = tinted;
        self
    }

    pub fn then_idle(mut self) -> Self {
        self.then_idle = true;
        self
    }

    pub fn looping_done(mut self) -> Self {
        self.looping_done = true;
        self
    }
}

fn lease_rate(track: Option<&Track>, request: &Request) -> Rate {
    if track.map_or(request.state == OrbState::Idle, |track| {
        track.resting(request)
    }) {
        resting_rate(request.slot)
    } else if request.family == OrbFamily::Matrix {
        MATRIX_RATE
    } else {
        Rate::Smooth
    }
}

fn reduced_hold(pose: Option<Still>, track: Option<&Track>, request: &Request, now: f64) -> bool {
    pose == Some(Still::Reduced)
        && request.then_idle
        && request.state == OrbState::Done
        && track.is_none_or(|track| track.holding(request, now))
}

impl RenderOnce for Orb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let request = Request {
            state: self.state,
            family: self.family,
            slot: f64::from(self.size.as_f32()),
            rest: self.rest.map(|rest| f64::from(rest.as_f32())),
            then_idle: self.then_idle,
            looping_done: self.looping_done,
            still: false,
        };
        if let Some(host) = layer::open_host() {
            return layer::Hosted::new(host, self, request).into_any_element();
        }
        let track = match self.track {
            Some(track) => track,
            None => window
                .use_keyed_state(self.id.clone(), cx, |_, _| OrbTrack::default())
                .read(cx)
                .clone(),
        };
        let pose = still(cx);
        let request = Request {
            still: pose.is_some(),
            ..request
        };
        let phase = self.phase;
        let now = seconds(cx) + phase;
        let reduced_hold = reduced_hold(pose, track.peek().as_ref(), &request, now);
        let rate = lease_rate(track.peek().as_ref(), &request);
        let inks = Inks::for_theme(theme(cx), self.tinted);
        let side = self.size;
        let orb = looping(
            self.id,
            Duration::from_secs_f64(IDLE_CYCLE),
            rate,
            move |_| {
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let now = seconds(cx) + phase;
                        let mut track = track.started(&request, now);
                        track.frame(&request, now, &inks);
                        let bounds = square(bounds, track.shown());
                        let (drawn, order) = track.drawn();
                        paint(drawn, order, bounds, window);
                    },
                )
                .size(side)
                .flex_none()
            },
        );
        if reduced_hold { orb.busy() } else { orb }.into_any_element()
    }
}

#[cfg(feature = "testing")]
pub fn orb_at(
    family: OrbFamily,
    state: OrbState,
    side: Pixels,
    t: f64,
    age: f64,
    inks: Inks,
) -> impl IntoElement {
    let drawn = prims(family, state, f64::from(side.as_f32()), t, age, &inks);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(&drawn, &mut Vec::new(), bounds, window),
    )
    .size(side)
    .flex_none()
}

#[cfg(test)]
mod phase_tests {
    use super::*;
    use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};

    fn rows() -> Vec<ElementId> {
        (0..6)
            .map(|row| ElementId::from(gpui::SharedString::from(format!("rail-status-{row}"))))
            .collect()
    }

    fn largest_gap(a: &Prims, b: &Prims) -> f64 {
        let dots = a
            .dots
            .iter()
            .zip(&b.dots)
            .map(|(p, q)| (p.x - q.x).abs() + (p.y - q.y).abs() + (p.a - q.a).abs());
        let strokes = a.strokes.iter().zip(&b.strokes).map(|(p, q)| {
            (p.x1 - q.x1).abs() + (p.y1 - q.y1).abs() + (p.x2 - q.x2).abs() + (p.y2 - q.y2).abs()
        });
        dots.chain(strokes).fold(0., f64::max)
    }

    #[test]
    fn rows_working_at_the_same_moment_each_draw_their_own_pose_with_a_steady_phase() {
        let inks = Inks::from_theme(&derive_theme(&DEFAULT_APPEARANCE));
        let rows = rows();
        for row in &rows {
            assert_eq!(phase_of(row), phase_of(&row.clone()));
            assert!((0. ..IDLE_CYCLE).contains(&phase_of(row)));
        }
        for family in [OrbFamily::Rings, OrbFamily::Dots, OrbFamily::Lattice] {
            let poses: Vec<Prims> = rows
                .iter()
                .map(|row| {
                    prims(
                        family,
                        OrbState::Working,
                        14.,
                        40. + phase_of(row),
                        5.,
                        &inks,
                    )
                })
                .collect();
            for (a, first) in poses.iter().enumerate() {
                for second in &poses[a + 1..] {
                    assert!(
                        largest_gap(first, second) > 0.05,
                        "{family:?}: two rows draw the same Working pose at once"
                    );
                }
            }
        }
    }

    #[test]
    fn one_sessions_orbs_in_the_rail_feed_and_tab_share_a_phase_that_other_sessions_do_not() {
        let rail = Orb::new("session-a-status").in_step_with("session-a");
        let feed = Orb::new("head-orb-turn-7").in_step_with("session-a");
        let other = Orb::new("session-b-status").in_step_with("session-b");
        assert_eq!(rail.phase, feed.phase, "one session draws one pose");
        assert_ne!(rail.phase, other.phase, "two sessions keep their own loops");
        assert_ne!(
            Orb::new("session-a-status").phase,
            Orb::new("head-orb-turn-7").phase,
            "orbs without a session key keep their own loops"
        );
    }
}
