use std::cell::{Ref, RefCell, RefMut};
use std::mem;
use std::rc::Rc;

use super::morph::{MORPH, Matches, lerp_into, match_prims};
use super::pen::{Nib, Pen, Prims};
use super::{Inks, OrbFamily, OrbState, TUNED_MIN, draw_into};
use crate::motion::CubicBezier;

pub const HOLD: f64 = 1.4;
pub const DONE_LOOP: f64 = 2.6;
pub const STILL_T: f64 = 1.3;
pub const SETTLED_AGE: f64 = 5.;
pub const RESIZE: f64 = 0.34;
pub const TRACKS_STARTED: &str = "orb tracks started";
const RESIZE_EASE: CubicBezier = CubicBezier::new(0.2, 0.8, 0.2, 1.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub state: OrbState,
    pub family: OrbFamily,
    pub slot: f64,
    pub rest: Option<f64>,
    pub then_idle: bool,
    pub looping_done: bool,
    pub still: bool,
}

impl Request {
    fn holds_done(&self) -> bool {
        self.then_idle && self.state == OrbState::Done
    }

    fn side_of(&self, state: OrbState) -> f64 {
        match (state, self.rest) {
            (OrbState::Idle, Some(rest)) => rest,
            _ => self.slot,
        }
    }
}

enum Source {
    Drawn(Prims),
    State {
        state: OrbState,
        family: OrbFamily,
        side: f64,
        at: f64,
    },
}

struct Morph {
    source: Source,
    start: f64,
    matches: Option<Matches>,
}

struct Resize {
    from: f64,
    start: f64,
}

pub struct Track {
    requested: OrbState,
    state: OrbState,
    family: OrbFamily,
    at: f64,
    morph: Option<Morph>,
    side: f64,
    resize: Option<Resize>,
    shown: f64,
    slot: f64,
    framed: f64,
    pen: Pen,
    last: Prims,
    target: Prims,
    source: Prims,
    order: Vec<usize>,
}

impl Track {
    pub fn new(request: &Request, now: f64) -> Self {
        gpui::frame_stats::count(TRACKS_STARTED);
        Self {
            requested: request.state,
            state: request.state,
            family: request.family,
            at: if request.holds_done() {
                now
            } else {
                now - SETTLED_AGE
            },
            morph: None,
            side: request.side_of(request.state),
            resize: None,
            shown: request.side_of(request.state),
            slot: request.slot,
            framed: now,
            pen: Pen::new(Nib::Soft, TUNED_MIN),
            last: Prims::default(),
            target: Prims::default(),
            source: Prims::default(),
            order: Vec::new(),
        }
    }

    pub fn state(&self) -> OrbState {
        self.state
    }

    pub fn morphing(&self) -> bool {
        self.morph.is_some()
    }

    pub fn resting(&self, request: &Request) -> bool {
        self.state == OrbState::Idle
            && request.state == OrbState::Idle
            && request.family == self.family
            && self.morph.is_none()
            && self.resize.is_none()
    }

    pub fn shown(&self) -> f64 {
        self.shown
    }

    pub fn holding(&self, request: &Request, now: f64) -> bool {
        request.holds_done()
            && (self.requested != request.state
                || (self.state == OrbState::Done && now - self.at <= HOLD))
    }

    pub(super) fn drawn(&mut self) -> (&Prims, &mut Vec<usize>) {
        (&self.last, &mut self.order)
    }

    fn begin(&mut self, to: OrbState, family: OrbFamily, now: f64, still: bool) {
        self.morph = (!still).then(|| Morph {
            source: if self.morph.is_some() {
                Source::Drawn(mem::take(&mut self.last))
            } else {
                Source::State {
                    state: self.state,
                    family: self.family,
                    side: self.side,
                    at: self.at,
                }
            },
            start: now,
            matches: None,
        });
        self.state = to;
        self.family = family;
        self.at = now;
    }

    pub fn frame(&mut self, request: &Request, now: f64, inks: &Inks) -> &Prims {
        let snap = request.still || now - self.framed > MORPH;
        self.framed = now;
        let asked = request.state;
        if asked != self.requested && asked == self.state && request.family == self.family {
            self.requested = asked;
        } else if asked != self.requested || request.family != self.family {
            let to = if asked != self.requested {
                asked
            } else {
                self.state
            };
            self.requested = asked;
            self.begin(to, request.family, now, snap);
        } else if request.holds_done() && self.state == asked && now - self.at > HOLD {
            self.begin(OrbState::Idle, request.family, now, snap);
        }
        if request.looping_done && self.state == self.requested {
            self.at += ((now - self.at) / DONE_LOOP).floor() * DONE_LOOP;
        }
        let t = if request.still { STILL_T } else { now };
        let age = if request.still {
            SETTLED_AGE
        } else {
            now - self.at
        };
        if snap {
            self.morph = None;
        }
        self.settle_side(request, now, snap);
        if let Some(morph) = &mut self.morph {
            let f = (now - morph.start) / MORPH;
            if f < 1. {
                draw_into(
                    &mut self.pen,
                    &mut self.target,
                    (self.family, self.state),
                    self.side,
                    (t, age),
                    inks,
                );
                let from = match &morph.source {
                    Source::Drawn(drawn) => drawn,
                    Source::State {
                        state,
                        family,
                        side,
                        at,
                    } => {
                        draw_into(
                            &mut self.pen,
                            &mut self.source,
                            (*family, *state),
                            *side,
                            (t, now - at),
                            inks,
                        );
                        &self.source
                    }
                };
                let target = &self.target;
                let matches = morph
                    .matches
                    .get_or_insert_with(|| match_prims(from, target));
                lerp_into(from, target, matches, f, inks.active, &mut self.last);
                return &self.last;
            }
            self.morph = None;
        }
        draw_into(
            &mut self.pen,
            &mut self.last,
            (self.family, self.state),
            self.side,
            (t, age),
            inks,
        );
        &self.last
    }

    fn settle_side(&mut self, request: &Request, now: f64, snap: bool) {
        let side = request.side_of(self.state);
        if side != self.side {
            self.resize = Some(Resize {
                from: self.shown,
                start: now,
            });
            self.side = side;
        }
        if snap || request.slot != self.slot {
            self.resize = None;
        }
        self.slot = request.slot;
        self.shown = match &self.resize {
            Some(resize) if now - resize.start < RESIZE => {
                let eased = f64::from(RESIZE_EASE.at(((now - resize.start) / RESIZE) as f32));
                resize.from + (side - resize.from) * eased
            }
            _ => {
                self.resize = None;
                side
            }
        };
    }
}

#[derive(Clone, Default)]
pub struct OrbTrack(Rc<RefCell<Option<Track>>>);

impl OrbTrack {
    pub(super) fn peek(&self) -> Ref<'_, Option<Track>> {
        self.0.borrow()
    }

    pub(super) fn started(&self, request: &Request, now: f64) -> RefMut<'_, Track> {
        RefMut::map(self.0.borrow_mut(), |track| {
            track.get_or_insert_with(|| Track::new(request, now))
        })
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
