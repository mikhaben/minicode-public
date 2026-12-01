use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, CursorStyle, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Styled, Window, canvas, point, px,
};

use crate::motion::{CubicBezier, still};
use crate::redraw::redraw_next_frame;
use crate::transition::{Transition, ease};

pub mod drag;

pub const REORDER: Duration = Duration::from_millis(380);
pub const REORDER_EASE: CubicBezier = CubicBezier::new(0.32, 0.72, 0., 1.);

pub fn grabbing_cursor() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| window.set_window_cursor_style(CursorStyle::ClosedHand),
    )
    .absolute()
    .inset_0()
}

struct Slide {
    from: f32,
    started: Instant,
}

#[derive(Default)]
struct State {
    order: Option<Vec<String>>,
    reordered: bool,
    origin: Pixels,
    tops: HashMap<String, Pixels>,
    slides: HashMap<String, Vec<Slide>>,
}

#[derive(Clone, Default)]
pub struct ReorderMotion(Rc<RefCell<State>>);

impl ReorderMotion {
    pub fn order(&self, ids: &[String]) {
        let mut state = self.0.borrow_mut();
        let same_members = state.order.as_ref().is_some_and(|last| {
            last.len() == ids.len() && {
                let last: HashSet<&String> = last.iter().collect();
                ids.iter().all(|id| last.contains(id))
            }
        });
        state.reordered = same_members && state.order.as_deref() != Some(ids);
        state.tops.retain(|id, _| ids.contains(id));
        state.slides.retain(|id, _| ids.contains(id));
        state.order = Some(ids.to_vec());
    }

    pub fn list(&self, child: impl IntoElement) -> AnyElement {
        Moving {
            motion: self.clone(),
            row: None,
            child: child.into_any_element(),
        }
        .into_any_element()
    }

    pub fn row(&self, id: impl Into<String>, child: impl IntoElement) -> AnyElement {
        Moving {
            motion: self.clone(),
            row: Some(id.into()),
            child: child.into_any_element(),
        }
        .into_any_element()
    }

    fn place(&self, id: &str, top: Pixels, now: Instant, reduced: bool) -> f32 {
        let mut state = self.0.borrow_mut();
        let top = top - state.origin;
        let previous = state.tops.insert(id.to_owned(), top);
        if reduced {
            state.slides.clear();
            return 0.;
        }
        if state.reordered
            && let Some(previous) = previous
            && previous != top
        {
            state.slides.entry(id.to_owned()).or_default().push(Slide {
                from: f32::from(previous - top),
                started: now,
            });
        }
        let Some(slides) = state.slides.get_mut(id) else {
            return 0.;
        };
        slides.retain(|slide| now.saturating_duration_since(slide.started) < REORDER);
        slides
            .iter()
            .map(|slide| {
                let progress = now.saturating_duration_since(slide.started).as_secs_f32()
                    / REORDER.as_secs_f32();
                slide.from * (1. - REORDER_EASE.at(progress))
            })
            .sum()
    }
}

struct Moving {
    motion: ReorderMotion,
    row: Option<String>,
    child: AnyElement,
}

impl IntoElement for Moving {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Moving {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(id) = &self.row else {
            self.motion.0.borrow_mut().origin = bounds.top();
            self.child.prepaint(window, cx);
            self.motion.0.borrow_mut().reordered = false;
            return;
        };
        let now = cx.background_executor().now();
        let offset = self
            .motion
            .place(id, bounds.top(), now, still(cx).is_some());
        if offset == 0. {
            self.child.prepaint(window, cx);
            return;
        }
        redraw_next_frame(window);
        let scale = window.scale_factor();
        let offset = (offset * scale).round() / scale;
        window.with_element_offset(point(px(0.), px(offset)), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

pub const MAKE_ROOM: Transition =
    Transition::new(Duration::from_millis(260), ease::THEME).still_when_reduced();

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub top: f32,
    pub bottom: f32,
}

impl Span {
    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
}

pub fn slot_at(spans: &[Span], y: f32) -> usize {
    spans
        .iter()
        .position(|span| y < span.bottom)
        .unwrap_or(spans.len().saturating_sub(1))
}

pub fn room(spans: &[Span], from: usize, to: usize) -> Vec<f32> {
    let lifted = spans[from].height();
    (0..spans.len())
        .map(|index| {
            if index == from {
                return if to <= from {
                    spans[to].top - spans[from].top
                } else {
                    spans[to].bottom - lifted - spans[from].top
                };
            }
            if from < to && index > from && index <= to {
                -lifted
            } else if from > to && index >= to && index < from {
                lifted
            } else {
                0.
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shift {
    from: f32,
    to: f32,
    started: Instant,
}

impl Shift {
    fn at(self, now: Instant, transition: Transition) -> f32 {
        let progress = transition.progress(now.saturating_duration_since(self.started));
        self.from + (self.to - self.from) * transition.ease.at(progress)
    }

    fn done(self, now: Instant, transition: Transition) -> bool {
        transition.progress(now.saturating_duration_since(self.started)) >= 1.
    }
}

#[derive(Clone, Debug)]
pub struct Shifts<K = String> {
    shifts: Vec<(K, Shift)>,
}

impl<K> Default for Shifts<K> {
    fn default() -> Self {
        Self { shifts: Vec::new() }
    }
}

impl<K: Eq> Shifts<K> {
    fn transition() -> Transition {
        MAKE_ROOM
    }

    fn get<Q: Eq + ?Sized>(&self, id: &Q) -> Option<&Shift>
    where
        K: Borrow<Q>,
    {
        self.shifts
            .iter()
            .find(|(own, _)| own.borrow() == id)
            .map(|(_, shift)| shift)
    }

    fn get_mut<Q: Eq + ?Sized>(&mut self, id: &Q) -> Option<&mut Shift>
    where
        K: Borrow<Q>,
    {
        self.shifts
            .iter_mut()
            .find(|(own, _)| own.borrow() == id)
            .map(|(_, shift)| shift)
    }

    fn insert<Q: Eq + ToOwned<Owned = K> + ?Sized>(&mut self, id: &Q, shift: Shift)
    where
        K: Borrow<Q>,
    {
        match self.get_mut(id) {
            Some(own) => *own = shift,
            None => self.shifts.push((id.to_owned(), shift)),
        }
    }

    pub fn aim<Q: Eq + ToOwned<Owned = K> + ?Sized>(&mut self, id: &Q, target: f32, now: Instant)
    where
        K: Borrow<Q>,
    {
        let current = self.at(id, now);
        match self.get(id) {
            Some(shift) if shift.to == target => {}
            _ => self.insert(
                id,
                Shift {
                    from: current,
                    to: target,
                    started: now,
                },
            ),
        }
    }

    pub fn seed<Q: Eq + ToOwned<Owned = K> + ?Sized>(
        &mut self,
        id: &Q,
        from: f32,
        target: f32,
        now: Instant,
    ) where
        K: Borrow<Q>,
    {
        self.insert(
            id,
            Shift {
                from,
                to: target,
                started: now,
            },
        );
    }

    pub fn rebase<Q: Eq + ?Sized>(&mut self, id: &Q, moved_by: f32)
    where
        K: Borrow<Q>,
    {
        if let Some(shift) = self.get_mut(id) {
            shift.from -= moved_by;
            shift.to -= moved_by;
        }
    }

    pub fn target<Q: Eq + ?Sized>(&self, id: &Q) -> f32
    where
        K: Borrow<Q>,
    {
        self.get(id).map_or(0., |shift| shift.to)
    }

    pub fn at<Q: Eq + ?Sized>(&self, id: &Q, now: Instant) -> f32
    where
        K: Borrow<Q>,
    {
        self.get(id)
            .map_or(0., |shift| shift.at(now, Self::transition()))
    }

    pub fn moving<Q: Eq + ?Sized>(&self, id: &Q, now: Instant) -> bool
    where
        K: Borrow<Q>,
    {
        self.get(id)
            .is_some_and(|shift| shift.from != shift.to && !shift.done(now, Self::transition()))
    }

    pub fn jump(&mut self) {
        for (_, shift) in &mut self.shifts {
            shift.from = shift.to;
        }
    }

    pub fn clear(&mut self) {
        self.shifts.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.shifts.is_empty()
    }

    pub fn settle(&mut self, now: Instant) {
        let transition = Self::transition();
        self.shifts.retain(|(_, shift)| {
            !(shift.to == 0. && (shift.from == shift.to || shift.done(now, transition)))
        });
    }
}

#[cfg(test)]
mod shift_tests {
    use super::*;

    fn spans(heights: &[f32]) -> Vec<Span> {
        let mut top = 0.;
        heights
            .iter()
            .map(|height| {
                let span = Span {
                    top,
                    bottom: top + height,
                };
                top += height;
                span
            })
            .collect()
    }

    #[test]
    fn the_slot_under_the_pointer_comes_from_the_base_layout() {
        let spans = spans(&[30., 50., 30.]);
        assert_eq!(slot_at(&spans, -10.), 0);
        assert_eq!(slot_at(&spans, 29.), 0);
        assert_eq!(slot_at(&spans, 30.), 1);
        assert_eq!(slot_at(&spans, 79.), 1);
        assert_eq!(slot_at(&spans, 500.), 2);
        assert_eq!(slot_at(&[], 5.), 0);
    }

    #[test]
    fn rows_between_make_room_by_the_lifted_height_and_the_placeholder_takes_the_slot() {
        let spans = spans(&[30., 50., 30., 40.]);
        assert_eq!(room(&spans, 0, 2), [80., -30., -30., 0.]);
        assert_eq!(room(&spans, 3, 1), [0., 40., 40., -80.]);
        assert_eq!(room(&spans, 1, 1), [0., 0., 0., 0.]);
        assert_eq!(room(&spans, 1, 3), [0., 70., -50., -50.]);
    }

    #[test]
    fn a_retarget_continues_from_the_drawn_offset_and_a_rebase_keeps_it_after_a_reorder() {
        let start = Instant::now();
        let mut shifts: Shifts = Shifts::default();
        shifts.aim("a", 40., start);
        let half = start + MAKE_ROOM.duration / 2;
        let drawn = shifts.at("a", half);
        assert!(drawn > 0. && drawn < 40., "{drawn}");
        shifts.aim("a", 0., half);
        assert_eq!(shifts.at("a", half), drawn, "no jump on retarget");
        shifts.aim("a", 40., half);
        shifts.rebase("a", 40.);
        assert_eq!(shifts.target("a"), 0.);
        assert_eq!(shifts.at("a", half), drawn - 40.);
        let done = half + MAKE_ROOM.duration;
        assert_eq!(shifts.at("a", done), 0.);
        assert!(!shifts.moving("a", done));
        shifts.settle(done);
        assert!(shifts.is_empty());
    }

    #[test]
    fn a_seeded_settle_starts_at_the_lifted_position_and_lands_at_rest() {
        let start = Instant::now();
        let mut shifts: Shifts = Shifts::default();
        shifts.seed("a", -120., 0., start);
        assert_eq!(shifts.at("a", start), -120.);
        assert!(shifts.moving("a", start));
        shifts.jump();
        assert_eq!(shifts.at("a", start), 0.);
    }
}
