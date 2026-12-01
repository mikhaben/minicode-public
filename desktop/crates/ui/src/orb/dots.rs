use std::f64::consts::{PI, TAU};

use super::AGENTS;
use super::pen::{
    Pen, Ring, SWEEP_EDGE, Turn, V3, add, back_and_forth, breath, clamp01, comet, dist, ease,
    faded_ends, fib_points, frac, gap_of, gap_signal, grains, hover, mul, pulse, rest, rest_yaw,
    sway, turn, wrap,
};

pub fn working(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.4);
    let n = pen.n(72., 12);
    let axis = Turn::new(0.6).z(Turn::new(t * 0.7).y([1., 0., 0.]));
    let spin = Turn::new(t * 0.9);
    for p in fib_points(n) {
        let p = spin.y(*p);
        let along = p[0] * axis[0] + p[1] * axis[1] + p[2] * axis[2];
        let b = (-along.powi(2) / 0.07).exp();
        pen.dot(p, 0.85 + 0.45 * b, 0.72 + 0.28 * b);
    }
}

pub fn background(pen: &mut Pen, t: f64, _: f64) {
    orbiter(pen, t, 1.5);
}

const ROW_SENDING_DOTS: usize = 6;

pub fn sending(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.25);
    let (n, bead, fade) = if pen.row {
        (ROW_SENDING_DOTS, 1.9, 0.15)
    } else {
        (pen.n(34., 9), 1.25, 0.25)
    };
    for i in 0..n {
        let f = frac(i as f64 / n as f64 + t * 0.55);
        let r = (1. - f) * 0.64 + 0.03;
        let a = i as f64 * 2.4 + f * 5.;
        pen.dot(
            [a.cos() * r, f * 1.8 - 0.9, a.sin() * r],
            bead - 0.6 * f,
            faded_ends(f, fade),
        );
    }
}

pub fn background_command(pen: &mut Pen, t: f64, _: f64) {
    orbiter(pen, t, 0.9);
}

const ORBITER_CORE_DEPTH: f64 = 2.4;

fn orbiter(pen: &mut Pen, t: f64, rate: f64) {
    pen.cam(0., 1.15);
    let n = pen.n(18., 8);
    let spin = Turn::new(t * 0.6);
    pen.zk = ORBITER_CORE_DEPTH;
    for p in fib_points(n) {
        pen.dot(mul(spin.y(*p), 0.82), 1., 0.9);
    }
    pen.zk = 1.;
    if pen.size >= 20. {
        let count = pen.n(22., 8) as f64;
        pen.ring_dots(Ring::full(0.82, count), 0.5, 0.6);
    }
    for j in 0..3 {
        let j = j as f64;
        let a = t * rate - j * 0.3;
        pen.mark(
            [a.cos() * 0.82, 0., a.sin() * 0.82],
            1.7 - j * 0.45,
            1. - j * 0.2,
        );
    }
}

pub fn attention(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.22, 0.3);
    let n = pen.n(46., 10);
    let r = 0.84 * breath(t);
    for p in fib_points(n) {
        pen.dot(mul(*p, r), 0.85, 0.62);
    }
    pen.mark([0.; 3], 2.3 + 0.3 * (t * 1.5).sin(), 1.);
}

pub fn error(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.3 + sway(t, 0.3, 0.35), 0.3);
    let n = pen.n(72., 14);
    let d = [0.58, 0.74, 0.34];
    let drift = mul(d, 0.26 + 0.05 * (t * 0.6).sin());
    let crack = Turn::new(-0.35);
    for p in fib_points(n) {
        let cap = p[0] * d[0] + p[1] * d[1] + p[2] * d[2] > 0.35;
        if cap {
            pen.dot(add(crack.z(mul(*p, 0.78)), drift), 0.9, 0.75);
        } else {
            pen.dot(mul(*p, 0.78), 0.9, 1.);
        }
    }
    pen.mark(mul(d, 0.3), 0.8, 0.8);
    pen.mark(add(mul(d, 0.42), [-0.3, 0.12, 0.]), 0.7, 0.6);
}

pub fn done(pen: &mut Pen, _: f64, age: f64) {
    pen.cam(0., 0.35);
    let n = pen.n(72., 12);
    let spin = Turn::new(0.6 + TAU * one_turn(age));
    for p in fib_points(n) {
        pen.dot(spin.y(*p), 0.9, 1.);
    }
}

const ONE_TURN: f64 = 1.1;

fn one_turn(age: f64) -> f64 {
    1. - (1. - (age / ONE_TURN).clamp(0., 1.)).powi(3)
}

pub fn idle(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(rest_yaw(t), 0.35);
    let n = pen.n(72., 12);
    let s = rest(t);
    for p in fib_points(n) {
        pen.dot(mul(*p, s), 0.9, 0.8);
    }
}

fn latitudes(pen: &mut Pen, mut each: impl FnMut(&mut Pen, V3, f64, f64)) {
    let rings = pen.n(11., 4);
    let per = pen.n(24., 7) as f64;
    for i in 0..=rings {
        let lat = -PI / 2. + i as f64 / rings as f64 * PI;
        let (sl, cl) = lat.sin_cos();
        let n = 1.max((cl * per).round() as usize);
        for j in 0..n {
            let lon = j as f64 / n as f64 * TAU;
            each(pen, [cl * lon.cos(), sl, cl * lon.sin()], lon, sl);
        }
    }
}

pub fn reading(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.45, 0.3);
    let f = frac(t * 0.4);
    let s = 1.1 - f * 2.2;
    let shown = faded_ends(f, SWEEP_EDGE);
    latitudes(pen, |pen, p, _, y| {
        let b = shown * (-(y - s).powi(2) / 0.06).exp();
        pen.dot(p, 0.85 + 0.6 * b, 0.55 + 0.45 * b);
    });
}

pub fn exploring(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.3, 0.4);
    latitudes(pen, |pen, p, lon, _| {
        let d = wrap(lon - t * 1.5);
        let b = (-(d * d) / 0.3).exp();
        pen.dot(p, 0.85 + 0.6 * b, 0.55 + 0.45 * b);
    });
}

pub fn editing(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.3, 0.2);
    let n = pen.n(30., 8);
    let head = back_and_forth(t * 0.4);
    let lean = Turn::new(-0.6);
    for strand in 0..2 {
        for i in 0..n {
            let f = i as f64 / (n - 1) as f64;
            let env = (PI * f).sin() * 0.46 + 0.1;
            let a = f * TAU * 1.5 + t * 1.8 + strand as f64 * PI;
            let behind = clamp01((head.at - f).signum() * head.heading);
            let b = (-(f - head.at).powi(2) / (0.02 * (1. + 2. * behind))).exp();
            pen.dot(
                lean.z([a.cos() * env, (f - 0.5) * 1.75, a.sin() * env]),
                0.9 + 0.7 * b,
                0.6 + 0.4 * b,
            );
        }
    }
}

pub fn running(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.3);
    let n = pen.n(36., 8);
    let spin = Turn::new(t * 0.3);
    for p in fib_points(n) {
        pen.dot(spin.y(*p), 0.65, 0.34);
    }
    let steps = pen.n(7., 3);
    for i in 0..3 {
        let i = i as f64;
        let (roll, pitch) = (Turn::new(i * 1.05), Turn::new(0.5 + i * 0.4));
        comet(
            pen,
            |back| {
                let a = t * (2.6 + i * 0.5) + i * 2. - back;
                pitch.x(roll.z([a.cos(), 0., a.sin()]))
            },
            steps,
            1.6,
        );
    }
}

pub fn web(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.5, 0.35);
    let n = pen.n(24., 7);
    let v = fib_points(n);
    let reach = 2.75 / (n as f64).sqrt();
    for i in 0..n {
        for j in i + 1..n {
            if dist(v[i], v[j]) <= reach {
                pen.line(v[i], v[j], 0.6, 0.8);
            }
        }
        pen.dot(v[i], 1.05, 0.95);
    }
}

pub fn tool(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.5, 1.);
    let (around, across) = (pen.n(13., 6), pen.n(8., 4));
    for i in 0..around {
        let u = i as f64 / around as f64 * TAU;
        for j in 0..across {
            let v = j as f64 / across as f64 * TAU + t * 0.9;
            let r = 0.62 + 0.28 * v.cos();
            pen.dot([r * u.cos(), 0.28 * v.sin(), r * u.sin()], 0.9, 1.);
        }
    }
}

pub fn agents(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0., 0.45);
    let n = pen.n(26., 6);
    for a in 0..AGENTS {
        let a = a as f64;
        let ph = t * 0.9 + a * TAU / AGENTS as f64;
        let c = [ph.cos() * 0.54, (t * 0.6 + a).sin() * 0.12, ph.sin() * 0.54];
        let spin = Turn::new(t * 1.5 + a);
        for p in fib_points(n) {
            pen.steady_dot(add(c, mul(spin.y(*p), 0.33)), 0.8, 1.);
        }
    }
}

pub fn compacting(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.5, 0.35);
    let n = pen.n(80., 14);
    let s = ease(0.5 + 0.5 * (t * 1.2).sin());
    for p in fib_points(n) {
        pen.dot(
            [
                p[0] * (0.5 + 0.5 * s),
                p[1] * (0.22 + 0.78 * s),
                p[2] * (0.5 + 0.5 * s),
            ],
            0.9,
            1.,
        );
    }
}

pub fn question(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.25, 0.5);
    let n = pen.n(90., 18);
    for p in fib_points(n) {
        if p[1] < 0.12 {
            pen.dot(add(mul(*p, 0.8), [0., -0.12, 0.]), 0.9, 1.);
        }
    }
    pen.mark([0., hover(t), 0.], 2.2, 1.);
}

pub fn limit(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(t * 0.22, 0.32);
    let rings = pen.n(6., 3);
    let widest = pen.n(16., 6) as f64;
    for s in [1., -1.] {
        for i in 1..=rings {
            let f = i as f64 / rings as f64;
            let m = 3.max((f * widest).round() as usize);
            for j in 0..m {
                let a = j as f64 / m as f64 * TAU + i as f64 * 0.5;
                pen.dot(
                    [a.cos() * f * 0.6, s * f * 0.82, a.sin() * f * 0.6],
                    0.85,
                    if s > 0. { 0.5 } else { 0.95 },
                );
            }
        }
    }
    pen.dot([0.; 3], 0.9, 1.);
    grains(pen, t);
}

pub fn retry(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.5, 0.3);
    let n = pen.n(36., 10);
    let q = turn(t);
    let squeeze = 1. - 0.45 * (PI * frac(q)).sin();
    for i in 0..n {
        let f = i as f64 / (n - 1) as f64;
        let a = f * TAU * 2.5 + q * TAU;
        let p = [a.cos() * 0.55, (f - 0.5) * 1.6 * squeeze, a.sin() * 0.55];
        if i == n - 1 {
            pen.mark(p, 1.9, 1.);
        } else {
            pen.dot(p, 0.9, 0.45 + 0.55 * f);
        }
    }
}

pub fn reconnect(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(sway(t, 0.25, 0.3), 0.3);
    let n = pen.n(64., 12);
    let g = gap_of(t);
    for p in fib_points(n) {
        let side = if p[0] < 0. { -g } else { g };
        pen.dot(add(mul(*p, 0.72), [side, 0., 0.]), 0.9, 0.85);
    }
    pen.mark([0., 0., 0.6], 1.3, gap_signal(g));
}

pub fn stopped(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.78 + sway(t, 0.1, 0.3), 0.6);
    let m = if pen.k < 0.45 { 2 } else { 3 };
    let s = 0.6 * pulse(t, 0.02, 0.8);
    let at = |i: usize| {
        if m == 2 {
            if i == 0 { -0.8 } else { 0.8 }
        } else {
            i as f64 - 1.
        }
    };
    for x in 0..m {
        for y in 0..m {
            for z in 0..m {
                pen.dot(mul([at(x), at(y), at(z)], s), 1., 1.);
            }
        }
    }
}

pub fn interrupted(pen: &mut Pen, t: f64, _: f64) {
    pen.cam(0.9 + sway(t, 0.3, 0.35), 0.3);
    let n = pen.n(100., 18);
    for p in fib_points(n) {
        if wrap(p[2].atan2(p[0]) - 2.).abs() > 0.85 {
            pen.dot(mul(*p, 0.84), 0.9, 1.);
        }
    }
}
