use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::AGENTS;
use super::pen::{
    IDLE_CYCLE, Pen, ROW_LINE_SCALE, Ring, SWEEP_EDGE, Turn, V3, add, back_and_forth, breath,
    clamp01, faded_ends, frac, gap_of, gap_signal, grains, hover, kick, pulse, rest, settle, sway,
    turn,
};

const SEGMENTS: f64 = 36.;
const IDLE_YAW: f64 = 0.6;
const IDLE_LEAN: f64 = 0.18;

fn solid_line(_: f64) -> f64 {
    1.
}

fn gyro(p: V3, i: usize, quarter: Turn) -> V3 {
    match i {
        0 => p,
        1 => quarter.x(p),
        _ => quarter.y(quarter.x(p)),
    }
}

pub fn working(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.2);
    let quarter = Turn::new(FRAC_PI_2);
    let (drift, lean) = (Turn::new(t * 0.2), Turn::new(0.45));
    let outer = Turn::new(t * 0.55);
    let middle = Turn::new(1.1 - t * 0.8);
    let inner = Turn::new(2.3 + t * 1.15);
    let mount = |p: V3| drift.y(lean.z(outer.y(p)));
    let ring = Ring::full(0.82, SEGMENTS);
    pen.ring_line(ring, |p| mount(quarter.x(p)), 1., solid_line);
    pen.ring_line(ring, |p| mount(middle.x(p)), 1., solid_line);
    pen.ring_line(
        ring,
        |p| mount(middle.x(inner.z(quarter.z(p)))),
        1.,
        solid_line,
    );
}

pub fn background(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 1.15);
    let a = t * 1.4;
    pen.ring_line(Ring::full(0.88, SEGMENTS), |p| p, 0.75, solid_line);
    let moon = Turn::new(1.1 + t * 0.4);
    pen.ring_line(Ring::full(0.32, 20.), |p| moon.x(p), 0.85, solid_line);
    pen.ring_line(Ring::arc(0.88, 12., a - 1.1, 1.1), |p| p, 1., |f| f);
    pen.dot([a.cos() * 0.88, 0., a.sin() * 0.88], 2.2, 1.);
}

pub fn sending(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.5);
    if pen.row {
        pen.line_scale = ROW_LINE_SCALE;
        for j in 0..3 {
            let f = frac(t * 0.6 + j as f64 / 3.);
            pen.ring_line(
                Ring::full((1. - f) * 0.6 + 0.25, 28.),
                level(f * 1.2 - 0.6),
                faded_ends(f, 0.3),
                solid_line,
            );
        }
        return;
    }
    for j in 0..3 {
        let f = frac(t * 0.6 + j as f64 / 3.);
        pen.ring_line(
            Ring::full((1. - f) * 0.62 + 0.05, 28.),
            level(f * 1.6 - 0.8),
            (PI * f).sin(),
            solid_line,
        );
    }
}

pub fn background_command(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 1.2);
    pen.ring_line(Ring::full(0.86, SEGMENTS), flat, 0.7, solid_line);
    let c = [(t * 0.8).cos() * 0.86, 0., (t * 0.8).sin() * 0.86];
    let lean = Turn::new(1.1);
    pen.ring_line(Ring::full(0.17, 14.), |p| add(c, lean.x(p)), 1., solid_line);
    pen.dot([0.; 3], 1.4, 0.9);
}

pub fn attention(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.25);
    let r = 0.82 * breath(t);
    let quarter = Turn::new(FRAC_PI_2);
    let (drift, lean) = (Turn::new(t * 0.25), Turn::new(0.4));
    for a in [0., FRAC_PI_2] {
        let spin = Turn::new(t * 0.3 + a);
        pen.ring_line(
            Ring::full(r, SEGMENTS),
            |p| drift.y(lean.z(spin.y(quarter.x(p)))),
            1.,
            solid_line,
        );
    }
    pen.dot([0.; 3], 2.2 + 0.3 * (t * 1.5).sin(), 1.);
}

pub fn error(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(sway(t, 0.25, 0.35), 0.3);
    if pen.row {
        pen.line_scale = ROW_LINE_SCALE;
    }
    let lean = Turn::new(1.2);
    pen.ring_line(
        Ring::arc(0.8, SEGMENTS, 0.5, TAU * 0.78),
        |p| lean.x(p),
        1.,
        solid_line,
    );
    let shard_roll = Turn::new(0.5);
    let lift = [0.2, 0.25 + 0.04 * (t * 0.6).sin(), 0.];
    pen.ring_line(
        Ring::arc(0.8, 8., 0.5 + TAU * 0.82, 0.7),
        |p| add(lean.x(shard_roll.z(p)), lift),
        0.8,
        solid_line,
    );
    let tilt = Turn::new(0.35 + 0.1 * (t * 0.7).sin());
    pen.ring_line(
        Ring::full(0.45, 24.),
        |p| add(shard_roll.z(tilt.x(p)), [-0.12, -0.3, 0.]),
        0.7,
        solid_line,
    );
}

pub fn done(pen: &mut Pen, t: f64, age: f64) {
    pen.cam(t * 0.12, 0.35);
    let swing = |rate: f64| Turn::new(1.1 * kick(age, 2.6, rate));
    let (first, second, third) = (swing(6.), swing(7.4), swing(8.8));
    let ring = Ring::full(0.82 * (1. + 0.05 * settle(age)), SEGMENTS);
    let quarter = Turn::new(FRAC_PI_2);
    pen.ring_line(ring, |p| first.x(p), 1., solid_line);
    pen.ring_line(ring, |p| quarter.x(second.z(p)), 1., solid_line);
    pen.ring_line(ring, |p| quarter.y(quarter.x(third.x(p))), 1., solid_line);
}

pub fn idle(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(IDLE_YAW, 0.35);
    let quarter = Turn::new(FRAC_PI_2);
    let r = 0.82 * rest(t);
    let lean = Turn::new(IDLE_LEAN);
    let circuit = t * TAU / IDLE_CYCLE;
    for (i, way) in [1., -1., 1.].into_iter().enumerate() {
        let heading = way * circuit + i as f64 * TAU / 3.;
        let (out, back) = (Turn::new(heading), Turn::new(-heading));
        pen.ring_line(
            Ring::full(r, SEGMENTS),
            |p| gyro(out.y(lean.x(back.y(p))), i, quarter),
            0.85,
            solid_line,
        );
    }
}

fn level(y: f64) -> impl Fn(V3) -> V3 {
    move |p| [p[0], y, p[2]]
}

fn flat(p: V3) -> V3 {
    p
}

fn teeth(count: f64) -> impl Fn(f64) -> f64 {
    move |f| if frac(f * count) < 0.62 { 1. } else { 0. }
}

pub fn reading(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.3, 0.5);
    let f = frac(t * 0.5);
    let s = 0.75 - f * 1.5;
    for (y, r) in [(0.56, 0.6), (0., 0.84), (-0.56, 0.6)] {
        let b = faded_ends(f, SWEEP_EDGE) * (-(y - s).powi(2) / 0.07).exp();
        pen.ring_line(Ring::full(r, SEGMENTS), level(y), 0.3 + 0.7 * b, solid_line);
    }
}

pub fn exploring(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.42);
    pen.ring_line(Ring::full(0.82, SEGMENTS), flat, 0.38, solid_line);
    let (quarter, spin) = (Turn::new(FRAC_PI_2), Turn::new(t * 1.8));
    pen.ring_line(
        Ring::full(0.82, SEGMENTS),
        |p| spin.y(quarter.x(p)),
        1.,
        solid_line,
    );
    pen.dot(spin.y([0.82, 0., 0.]), 1.5, 1.);
}

pub fn editing(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.4, 0.55);
    let len = TAU * back_and_forth(t * 0.4).at;
    pen.ring_line(Ring::full(0.8, SEGMENTS), flat, 0.2, solid_line);
    pen.ring_line(
        Ring::arc(0.8, SEGMENTS, 0., len.max(0.01)),
        flat,
        1.,
        solid_line,
    );
    pen.dot([len.cos() * 0.8, 0., len.sin() * 0.8], 1.9, 1.);
}

pub fn running(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.3, 0.6);
    pen.ring_line(Ring::arc(0.84, SEGMENTS, t * 3.2, 2.3), flat, 1., |f| f);
    let lean = Turn::new(0.9);
    pen.ring_line(
        Ring::arc(0.46, 24., -t * 2.3, 2.),
        |p| lean.x(p),
        0.85,
        |f| 1. - f,
    );
}

pub fn web(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.35);
    let (drift, lean) = (Turn::new(t * 0.25), Turn::new(0.3));
    let globe = |p: V3| drift.y(lean.z(p));
    pen.ring_line(Ring::full(0.84, SEGMENTS), globe, 0.5, solid_line);
    for y in [0.5, -0.5] {
        pen.ring_line(
            Ring::full(0.68, SEGMENTS),
            |p| globe([p[0], y, p[2]]),
            0.32,
            solid_line,
        );
    }
    let quarter = Turn::new(FRAC_PI_2);
    for i in 0..3 {
        let spin = Turn::new(i as f64 * PI / 3. + t * 0.5);
        pen.ring_line(
            Ring::full(0.84, SEGMENTS),
            |p| globe(spin.y(quarter.x(p))),
            0.75,
            solid_line,
        );
    }
}

pub fn tool(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.5, 0.95);
    pen.ring_line(Ring::arc(0.84, 64., t * 0.9, TAU), flat, 1., teeth(8.));
    pen.ring_line(Ring::arc(0.46, 48., -t * 1.6, TAU), flat, 0.9, teeth(5.));
    pen.dot([0.; 3], 1.3, 1.);
}

pub fn agents(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.5);
    pen.ring_line(Ring::full(0.56, SEGMENTS), flat, 0.18, solid_line);
    for a in 0..AGENTS {
        let a = a as f64;
        let ph = t * 0.9 + a * TAU / AGENTS as f64;
        let c = [ph.cos() * 0.56, 0., ph.sin() * 0.56];
        let roll = Turn::new(t * 2. + a);
        pen.ring_line(Ring::full(0.3, 20.), |p| add(c, roll.x(p)), 1., solid_line);
    }
}

pub fn compacting(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.85);
    for j in 0..3 {
        let f = frac(t * 0.5 + j as f64 / 3.);
        let r = 0.9 * (1. - f);
        pen.ring_line(
            Ring::full(r.max(0.02), SEGMENTS),
            flat,
            clamp01(r / 0.6) * faded_ends(f, SWEEP_EDGE),
            solid_line,
        );
    }
    pen.dot([0.; 3], 1.3, 1.);
}

pub fn question(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.5 + 0.08 * (t * 0.6).sin());
    for (y, r, a) in [(-0.62, 0.3, 0.6), (-0.3, 0.62, 0.8), (0.05, 0.8, 1.)] {
        pen.ring_line(Ring::full(r, SEGMENTS), level(y), a, solid_line);
    }
    pen.dot([0., hover(t), 0.], 2.2, 1.);
}

pub fn limit(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.42 + 0.06 * (t * 0.5).sin());
    for (y, r, a) in [
        (0.8, 0.6, 0.5),
        (0.42, 0.32, 0.5),
        (-0.42, 0.32, 0.95),
        (-0.8, 0.6, 0.95),
    ] {
        pen.ring_line(Ring::full(r, SEGMENTS), level(y), a, solid_line);
    }
    pen.dot([0.; 3], 0.9, 1.);
    grains(pen, t);
}

pub fn retry(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.4, 0.3);
    let q = turn(t) * PI;
    let (roll, quarter, back) = (Turn::new(q), Turn::new(FRAC_PI_2), Turn::new(-q));
    pen.ring_line(Ring::full(0.82, SEGMENTS), |p| roll.x(p), 1., solid_line);
    pen.ring_line(
        Ring::full(0.46, 28.),
        |p| back.z(quarter.x(p)),
        0.7,
        solid_line,
    );
    pen.dot(roll.x([0., 0., 0.82]), 1.8, 1.);
}

pub fn reconnect(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.2);
    let g = gap_of(t);
    let quarter = Turn::new(FRAC_PI_2);
    for s in [-1., 1.] {
        let face = Turn::new(s * 0.7);
        pen.ring_line(
            Ring::full(0.5, 28.),
            |p| add(face.y(quarter.x(p)), [s * (0.3 + g), 0., 0.]),
            0.9,
            solid_line,
        );
    }
    pen.dot([0., 0., 0.6], 1.3, gap_signal(g));
}

pub fn stopped(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.45 + 0.03 * (t * 0.5).sin());
    let r = 0.62 * pulse(t, 0.02, 0.8);
    for y in [-0.5, 0., 0.5] {
        pen.ring_line(Ring::full(r, SEGMENTS), level(y), 0.95, solid_line);
    }
}

fn ends(ring: Ring) -> [V3; 2] {
    [ring.from, ring.from + ring.len].map(|a| [a.cos() * ring.r, 0., a.sin() * ring.r])
}

pub fn interrupted(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.3 + sway(t, 0.25, 0.35), 0.3);
    let (lean, twist) = (Turn::new(0.5), Turn::new(1.3));
    let first = Ring::arc(0.82, 26., 0., TAU * 0.62);
    let second = Ring::arc(0.82, 20., 1., TAU * 0.45);
    pen.ring_line(first, |p| lean.x(p), 1., solid_line);
    pen.ring_line(second, |p| twist.z(lean.x(p)), 0.8, solid_line);
    for p in ends(first) {
        pen.dot(lean.x(p), 1., 1.);
    }
    for p in ends(second) {
        pen.dot(twist.z(lean.x(p)), 1., 1.);
    }
}
