use std::f64::consts::{PI, TAU};

use gpui::Rgba;

use super::OrbState;
use super::palette::Inks;
use super::pen::{Dot, IDLE_CYCLE, Prims, clamp01, frac};
use super::track::DONE_LOOP;

pub const FEED_GRID_FROM: f64 = 24.;
const ROW_GRID: usize = 5;
const FEED_GRID: usize = 7;
const CELLS: usize = FEED_GRID * FEED_GRID;
const PAD: f64 = 0.04;
const ROW_DOT: f64 = 0.4;
const FEED_DOT: f64 = 0.37;
const ROW_OFF: f64 = 0.1;
const FEED_OFF: f64 = 0.12;
const LIT_FLOOR: f64 = 0.16;
const HOT_SPAN: f64 = 0.2;
const HALO_SCALE: f64 = 1.9;
const HALO_ALPHA: f64 = 0.22;
const UNLIT: f64 = 0.03;
const WHITE: Rgba = Rgba {
    r: 1.,
    g: 1.,
    b: 1.,
    a: 1.,
};

pub fn grid_of(slot: f64) -> usize {
    if slot < FEED_GRID_FROM {
        ROW_GRID
    } else {
        FEED_GRID
    }
}

struct Grid {
    n: usize,
    v: [f64; CELLS],
}

impl Grid {
    fn new(n: usize) -> Self {
        Self { n, v: [0.; CELLS] }
    }

    fn c(&self) -> f64 {
        (self.n as f64 - 1.) / 2.
    }

    fn nf(&self) -> f64 {
        self.n as f64
    }

    fn put(&mut self, x: f64, y: f64, v: f64) {
        let (x, y) = (x.round(), y.round());
        if x < 0. || y < 0. || x >= self.nf() || y >= self.nf() {
            return;
        }
        let i = y as usize * self.n + x as usize;
        if v > self.v[i] {
            self.v[i] = v;
        }
    }

    fn rows(&mut self, rows: &[&str], v: f64) {
        for (y, row) in rows.iter().enumerate() {
            for (x, cell) in row.bytes().enumerate() {
                if cell == b'#' {
                    self.put(x as f64, y as f64, v);
                }
            }
        }
    }

    fn perimeter(&self) -> Vec<(f64, f64)> {
        let n = self.nf();
        let mut out = Vec::with_capacity(4 * self.n);
        out.extend((0..self.n).map(|x| (x as f64, 0.)));
        out.extend((1..self.n).map(|y| (n - 1., y as f64)));
        out.extend((0..self.n - 1).rev().map(|x| (x as f64, n - 1.)));
        out.extend((1..self.n - 1).rev().map(|y| (0., y as f64)));
        out
    }

    fn lines(&self) -> [f64; 3] {
        if self.n == ROW_GRID {
            [0., 2., 4.]
        } else {
            [1., 3., 5.]
        }
    }
}

fn hash(i: f64) -> f64 {
    frac((i * 127.1 + 311.7).sin() * 43_758.545_3)
}

fn smooth(x: f64) -> f64 {
    x * x * (3. - 2. * x)
}

fn bump(x: f64, w: f64) -> f64 {
    (-(x / w).powi(2)).exp()
}

fn sparkle(g: &mut Grid, t: f64) {
    for i in 0..g.n * g.n {
        let i_f = i as f64;
        let wave = (t * (1.5 + hash(i_f + 40.) * 2.4) + hash(i_f) * TAU).sin();
        g.v[i] = wave.max(0.).powi(7) * 1.2;
    }
}

const READ_EVERY: f64 = 2.6;

fn line_length(g: &Grid, k: usize) -> usize {
    if k == 2 { g.n - 2 } else { g.n }
}

fn reading(g: &mut Grid, t: f64) {
    let lines = g.lines();
    let total: usize = (0..lines.len()).map(|k| line_length(g, k)).sum();
    let head = (frac(t / READ_EVERY) * (total + 3) as f64).floor();
    let mut at = 0.;
    for (k, &y) in lines.iter().enumerate() {
        for x in 0..line_length(g, k) {
            let v = if at == head {
                1.2
            } else if at < head {
                0.55
            } else {
                0.2
            };
            g.put(x as f64, y, v);
            at += 1.;
        }
    }
}

fn exploring(g: &mut Grid, t: f64) {
    let c = g.c();
    for k in 0..5 {
        let at = t - f64::from(k) * 0.09;
        let (x, y) = (
            c + c * 0.9 * (at * 1.7).sin(),
            c + c * 0.9 * (at * 1.13 + 1.3).sin(),
        );
        g.put(
            x,
            y,
            if k == 0 {
                1.2
            } else {
                0.75 - f64::from(k) * 0.14
            },
        );
    }
}

const REWRITE_EVERY: f64 = 2.4;

fn editing(g: &mut Grid, t: f64) {
    let lines = g.lines();
    let n = g.nf();
    let which = (t / REWRITE_EVERY).floor().rem_euclid(lines.len() as f64) as usize;
    let at = frac(t / REWRITE_EVERY);
    let eraser = at / 0.4 * n;
    for (k, &y) in lines.iter().enumerate() {
        for x in 0..line_length(g, k) {
            let xf = x as f64;
            if k != which {
                g.put(xf, y, 0.22);
                continue;
            }
            let gone = if at < 0.4 {
                xf < eraser
            } else {
                at < 0.5 || xf >= (at - 0.5) / 0.35 * n
            };
            let v = if gone {
                0.
            } else if at >= 0.5 {
                0.22 + 0.95 * clamp01(1. - (at - 0.85) / 0.15)
            } else {
                0.22
            };
            g.put(xf, y, v);
            if at < 0.4 && (xf - eraser).abs() < 0.6 {
                g.put(xf, y, 1.2);
            }
        }
    }
}

fn terminal(g: &mut Grid, t: f64) {
    let n = g.n;
    let step = (t / 0.32).floor();
    for y in 0..n - 1 {
        let line = step + y as f64;
        let len = 1 + (hash(line * 3.7) * (n as f64 - 2.)).floor() as usize;
        let shade = if y == n - 2 {
            0.75
        } else {
            0.22 + 0.3 * (y as f64 / (n as f64 - 2.))
        };
        for x in 0..len {
            g.put(x as f64, y as f64, shade);
        }
    }
    let last = n as f64 - 1.;
    g.put(0., last, 0.95);
    if (t * 7.).sin() > 0. {
        g.put(2., last, 1.15);
    }
}

fn globe(g: &mut Grid, t: f64) {
    let c = g.c();
    let rx = (c * (t * 1.4).cos().abs()).max(0.2);
    for y in 0..g.n {
        for x in 0..g.n {
            let (xf, yf) = (x as f64, y as f64);
            if ((xf - c).hypot(yf - c) - c).abs() < 0.55 {
                g.put(xf, yf, 0.4);
            }
        }
    }
    for x in 0..g.n {
        if (x as f64 - c).abs() < c {
            g.put(x as f64, c, 0.35);
        }
    }
    for y in 0..g.n {
        let yf = y as f64;
        let w = rx * (1. - ((yf - c) / c).powi(2)).max(0.).sqrt();
        g.put(c + w, yf, 0.95);
        g.put(c - w, yf, 0.95);
    }
}

fn spokes(g: &mut Grid, t: f64) {
    let c = g.c();
    let a = t * 2.2;
    for k in 0..4 {
        let angle = a + f64::from(k) * TAU / 4.;
        let mut r = 1.;
        while r <= c {
            let tip = (r - c.ceil()).abs() < f64::EPSILON;
            g.put(
                c + angle.cos() * r,
                c + angle.sin() * r,
                if tip { 1.1 } else { 0.75 },
            );
            r += 1.;
        }
    }
    g.put(c, c, 0.6);
}

fn agents(g: &mut Grid, t: f64) {
    let c = g.c();
    let r = c * 0.95;
    for j in 0..2 {
        for k in 0..4 {
            let a = t * 2. + f64::from(j) * PI - f64::from(k) * 0.32;
            g.put(
                c + r * a.cos(),
                c + r * a.sin(),
                if k == 0 {
                    1.2
                } else {
                    0.7 - f64::from(k) * 0.17
                },
            );
        }
    }
    g.put(c, c, 0.5);
}

fn snake(g: &mut Grid, t: f64) {
    let c = g.c();
    let ring = g.perimeter();
    let len = ring.len();
    let head = (frac(t / 2.4) * len as f64).floor() as usize;
    for k in 0..4 {
        let (x, y) = ring[(head + len - k) % len];
        g.put(x, y, if k == 0 { 1.15 } else { 0.75 - k as f64 * 0.18 });
    }
    g.put(c, c, 0.4);
}

fn background_command(g: &mut Grid, t: f64) {
    snake(g, t);
    let c = g.c();
    g.put(c - 1., c, 0.7);
    g.put(c + 1., c, if (t * 5.).sin() > 0. { 1.1 } else { 0.2 });
}

fn squeeze(g: &mut Grid, t: f64) {
    let c = g.c();
    let f = frac(t / 1.8);
    let w = (g.nf() - 1.) * (1. - 0.85 * f * f) / 2.;
    for y in 1..g.n - 1 {
        for x in 0..g.n {
            let d = (x as f64 - c).abs();
            if d <= w + 0.01 {
                g.put(x as f64, y as f64, if w - d < 0.6 { 0.95 } else { 0.4 });
            }
        }
    }
    if f > 0.8 {
        for y in 1..g.n - 1 {
            g.put(c, y as f64, 1.15);
        }
    }
}

fn rise(g: &mut Grid, t: f64) {
    let c = g.c();
    let n = g.nf();
    let y = n - 2. - frac(t / 0.95) * (n - 1.);
    for x in [c - 1., c, c + 1.] {
        g.put(x, n - 1., 0.55);
    }
    g.put(c, y, 1.2);
    g.put(c, y + 1., 0.6);
    g.put(c, y + 2., 0.3);
}

const DIAMOND_STEPS: [(i32, f64); 4] = [(0, 0.22), (1, 0.46), (2, 0.98), (3, 1.22)];
const DIAMOND_CYCLE: f64 = 1.5;

fn diamond(g: &mut Grid, t: f64) {
    let c = g.c();
    let at = frac(t / DIAMOND_CYCLE) * DIAMOND_CYCLE;
    let step = DIAMOND_STEPS.iter().position(|&(_, end)| at < end);
    let ring = step.map(|i| DIAMOND_STEPS[i].0);
    let trail = step.filter(|&i| i > 0).map(|i| DIAMOND_STEPS[i - 1].0);
    let fade = if ring == Some(3) { 0.55 } else { 1. };
    for y in 0..g.n {
        for x in 0..g.n {
            let (dx, dy) = ((x as f64 - c).abs(), (y as f64 - c).abs());
            let m = (dx + dy).round() as i32;
            let tip = dx == 0. || dy == 0.;
            if Some(m) == ring {
                let v = match m {
                    0 => 1.2,
                    _ if tip => 1.22,
                    _ => 0.85,
                };
                g.put(x as f64, y as f64, v * fade);
            } else if Some(m) == trail {
                g.put(x as f64, y as f64, 0.28 * fade);
            }
        }
    }
    g.put(c, c, if ring == Some(0) { 1.2 } else { 0.22 });
}

const QUESTION_ROW: [(f64, f64); 7] = [
    (0., 1.),
    (1., 0.),
    (2., 0.),
    (3., 0.),
    (4., 1.),
    (3., 2.),
    (2., 2.),
];
const QUESTION_FEED: [(f64, f64); 8] = [
    (1., 1.),
    (2., 0.),
    (3., 0.),
    (4., 0.),
    (5., 1.),
    (5., 2.),
    (4., 3.),
    (3., 4.),
];
const QUESTION_CYCLE: f64 = 3.4;

fn drawn_question(g: &mut Grid, t: f64) {
    let at = frac(t / QUESTION_CYCLE) * QUESTION_CYCLE;
    let (curve, dot): (&[(f64, f64)], (f64, f64)) = if g.n == ROW_GRID {
        (&QUESTION_ROW, (2., 4.))
    } else {
        (&QUESTION_FEED, (3., 6.))
    };
    let fade = if at > 3. { 1. - (at - 3.) / 0.4 } else { 1. };
    let count = curve.len() as f64;
    let drawn = count.min(at / 0.8 * count);
    for (i, &(x, y)) in curve.iter().enumerate() {
        let i = i as f64;
        if i < drawn {
            let head = i == drawn.ceil() - 1. && drawn < count;
            g.put(x, y, if head { 1.2 } else { 0.85 } * fade);
        }
    }
    if at > 0.85 {
        let f = ((at - 0.85) / 0.5).min(1.);
        let fall = if f < 0.6 {
            (f / 0.6).powi(2)
        } else {
            1. - 0.35 * ((f - 0.6) / 0.4 * PI).sin()
        };
        let v = if f < 1. {
            1.2
        } else {
            0.95 + 0.2 * (at * 6.).sin()
        };
        g.put(dot.0, dot.1 * fall, v * fade);
    }
}

const TANK_CYCLE: f64 = 4.;

fn tank(g: &mut Grid, t: f64) {
    let at = frac(t / TANK_CYCLE) * TANK_CYCLE;
    let n = g.nf();
    let level = if at < 1.3 {
        smooth(at / 1.3)
    } else if at < 3.4 {
        1.
    } else {
        1. - smooth((at - 3.4) / 0.6)
    };
    let height = level * (n - 1.);
    let hit = bump(at - 1.32, 0.12);
    for x in 0..g.n {
        let xf = x as f64;
        g.put(xf, 0., 0.45 + 0.75 * hit);
        let calm = if level > 0.95 { 0.6 } else { 1. };
        let surface = n - height + 0.35 * (t * 4. + xf * 1.1).sin() * calm;
        for y in 1..g.n {
            let yf = y as f64;
            if yf >= surface {
                g.put(xf, yf, if yf < surface + 1. { 0.8 } else { 0.35 });
            }
        }
    }
}

fn arc(g: &mut Grid, t: f64) {
    let ring = g.perimeter();
    let len = ring.len();
    let head = (frac(t / 1.2) * len as f64).floor() as usize;
    let span = (len as f64 * 0.7).round() as usize;
    for k in 0..span {
        let (x, y) = ring[(head + len - k) % len];
        let v = if k == 0 {
            1.15
        } else {
            0.25 + 0.6 * (1. - k as f64 / span as f64)
        };
        g.put(x, y, v);
    }
}

fn ripple(g: &mut Grid, t: f64) {
    let c = g.c();
    let r = frac(t / 1.6) * c * 1.6;
    for y in 0..g.n {
        for x in 0..g.n {
            let d = (x as f64 - c).hypot(y as f64 - c);
            g.put(x as f64, y as f64, (1. - (d - r).abs() * 1.2).max(0.) * 0.8);
        }
    }
    g.put(c, c, 0.5);
}

const CROSS_ROW: [&str; 5] = ["#...#", ".#.#.", "..#..", ".#.#.", "#...#"];
const CROSS_FEED: [&str; 7] = [
    ".......", ".#...#.", "..#.#..", "...#...", "..#.#..", ".#...#.", ".......",
];
const GLITCH_EVERY: f64 = 2.8;

fn breath(t: f64) -> f64 {
    0.9 + 0.1 * (t * 1.6).sin()
}

fn cross(g: &mut Grid, t: f64, age: f64) {
    let v = 0.9 * breath(t);
    if g.n == ROW_GRID {
        g.rows(&CROSS_ROW, v);
    } else {
        g.rows(&CROSS_FEED, v);
    }
    if age < 0.5 && (age * 40.).sin() < 0. {
        for v in &mut g.v {
            *v *= 0.3;
        }
    }
    if frac(t / GLITCH_EVERY) > 0.04 {
        return;
    }
    let n = g.n;
    let held = g.v;
    for y in 0..n {
        for x in 0..n {
            let from = if y % 2 == 1 {
                x.checked_add(1)
            } else {
                x.checked_sub(1)
            };
            g.v[y * n + x] = from
                .filter(|&s| s < n)
                .map_or(0., |s| held[y * n + s] * 1.25);
        }
    }
}

const CHECK_ROW: [(f64, f64); 5] = [(0., 3.), (1., 4.), (2., 3.), (3., 2.), (4., 1.)];
const CHECK_FEED: [(f64, f64); 7] = [
    (0., 3.),
    (1., 4.),
    (2., 5.),
    (3., 4.),
    (4., 3.),
    (5., 2.),
    (6., 1.),
];

fn check(g: &mut Grid, age: f64) {
    let cells: &[(f64, f64)] = if g.n == ROW_GRID {
        &CHECK_ROW
    } else {
        &CHECK_FEED
    };
    let count = cells.len() as f64;
    let head = (frac(age / DONE_LOOP) * DONE_LOOP / CHECK_SWEEP * count).floor();
    for (i, &(x, y)) in cells.iter().enumerate() {
        g.put(x, y, if i as f64 == head { 1.2 } else { 0.85 });
    }
}

const CHECK_SWEEP: f64 = 0.6;

fn idle(g: &mut Grid, t: f64) {
    let c = g.c();
    g.put(c, c, 0.6 + 0.12 * (t * TAU / IDLE_CYCLE).cos());
}

const STOP_ROW: [&str; 5] = [".....", ".###.", ".###.", ".###.", "....."];
const STOP_FEED: [&str; 7] = [
    ".......", ".......", "..###..", "..###..", "..###..", ".......", ".......",
];
const PAUSE_ROW: [&str; 5] = [".....", ".#.#.", ".#.#.", ".#.#.", "....."];
const PAUSE_FEED: [&str; 7] = [
    ".......", "..#.#..", "..#.#..", "..#.#..", "..#.#..", "..#.#..", ".......",
];

const LETTERS: [[&str; 5]; 6] = [
    ["####.", "#...#", "####.", "#..#.", "#...#"],
    ["#####", "#....", "####.", "#....", "#####"],
    [".###.", "#...#", "#####", "#...#", "#...#"],
    [".####", "#....", ".###.", "....#", "####."],
    [".###.", "#...#", "#...#", "#...#", ".###."],
    ["#...#", "#..#.", "###..", "#..#.", "#...#"],
];
const LETTER_EVERY: f64 = 0.7;

fn lit(letter: &[&str; 5], x: usize, y: usize) -> bool {
    letter[y].as_bytes()[x] == b'#'
}

fn letters(g: &mut Grid, t: f64) {
    if g.n == ROW_GRID {
        wave(g, t);
        return;
    }
    let k = (t / LETTER_EVERY).floor() as usize;
    let f = frac(t / LETTER_EVERY);
    let (now, next) = (
        &LETTERS[k % LETTERS.len()],
        &LETTERS[(k + 1) % LETTERS.len()],
    );
    for y in 0..5 {
        for x in 0..5 {
            let swapped = f > 0.62 + 0.3 * hash((y * 5 + x) as f64);
            let (was, will) = (lit(now, x, y), lit(next, x, y));
            if swapped && will {
                let fresh = !was && f < 0.98;
                g.put(
                    (x + 1) as f64,
                    (y + 1) as f64,
                    if fresh { 1.15 } else { 0.8 },
                );
            } else if !swapped && was {
                g.put((x + 1) as f64, (y + 1) as f64, 0.8);
            }
        }
    }
}

fn wave(g: &mut Grid, t: f64) {
    let c = g.c();
    for x in 0..g.n {
        let xf = x as f64;
        let head = if x == g.n - 1 { 1.15 } else { 0.85 };
        g.put(xf, c + c * 0.8 * (t * 3. - xf * 0.9).sin(), head);
        g.put(xf, c + c * 0.8 * ((t - 0.12) * 3. - xf * 0.9).sin(), 0.3);
    }
}

fn pattern(g: &mut Grid, state: OrbState, t: f64, age: f64) {
    use OrbState as S;
    let row = g.n == ROW_GRID;
    match state {
        S::Working | S::Thinking => sparkle(g, t),
        S::Writing => letters(g, t),
        S::Reading => reading(g, t),
        S::Exploring => exploring(g, t),
        S::Editing => editing(g, t),
        S::Running => terminal(g, t),
        S::Web => globe(g, t),
        S::Tool => spokes(g, t),
        S::Agents => agents(g, t),
        S::Background => snake(g, t),
        S::BackgroundCommand => background_command(g, t),
        S::Compacting => squeeze(g, t),
        S::Sending => rise(g, t),
        S::Attention => diamond(g, t),
        S::Question if row => diamond(g, t),
        S::Question => drawn_question(g, t),
        S::Limit => tank(g, t),
        S::Retry => arc(g, t),
        S::Reconnect => ripple(g, t),
        S::Error => cross(g, t, age),
        S::Done => check(g, age),
        S::Idle => idle(g, t),
        S::Stopped => g.rows(if row { &STOP_ROW } else { &STOP_FEED }, 0.7 * breath(t)),
        S::Interrupted => g.rows(if row { &PAUSE_ROW } else { &PAUSE_FEED }, 0.7 * breath(t)),
    }
}

fn whiten(ink: Rgba, f: f64) -> Rgba {
    let f = f as f32;
    Rgba {
        r: ink.r + (WHITE.r - ink.r) * f,
        g: ink.g + (WHITE.g - ink.g) * f,
        b: ink.b + (WHITE.b - ink.b) * f,
        a: ink.a,
    }
}

pub fn draw(state: OrbState, slot: f64, (t, age): (f64, f64), inks: &Inks, out: &mut Prims) {
    let n = grid_of(slot);
    let mut grid = Grid::new(n);
    pattern(&mut grid, state, t, age);
    let ink = inks.of(state);
    let row = n == ROW_GRID;
    let pitch = slot * (1. - 2. * PAD) / n as f64;
    let r = pitch * if row { ROW_DOT } else { FEED_DOT };
    let off = if row { ROW_OFF } else { FEED_OFF };
    out.size = slot;
    out.strokes.clear();
    out.dots.clear();
    out.dots.reserve(n * n + n);
    for y in 0..n {
        for x in 0..n {
            let v = grid.v[y * n + x];
            let (cx, cy) = (
                slot * PAD + pitch * (x as f64 + 0.5),
                slot * PAD + pitch * (y as f64 + 0.5),
            );
            let heat = clamp01((v - 1.) / HOT_SPAN);
            if !row {
                out.dots.push(Dot {
                    x: cx,
                    y: cy,
                    z: -1.,
                    r: r * HALO_SCALE,
                    a: HALO_ALPHA * heat,
                    ink,
                });
            }
            out.dots.push(Dot {
                x: cx,
                y: cy,
                z: 0.,
                r,
                a: if v <= UNLIT {
                    off
                } else {
                    LIT_FLOOR + (1. - LIT_FLOOR) * clamp01(v)
                },
                ink: whiten(ink, heat),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};

    fn drawn(state: OrbState, slot: f64, t: f64, inks: &Inks) -> Prims {
        let mut out = Prims::default();
        draw(state, slot, (t, t), inks, &mut out);
        out
    }

    #[test]
    fn a_feed_grid_keeps_every_dot_in_place_across_frames_so_a_morph_pairs_the_same_leds() {
        let inks = Inks::from_theme(&derive_theme(&DEFAULT_APPEARANCE));
        let layout = |drawn: Prims| -> Vec<(f64, f64, f64)> {
            drawn.dots.iter().map(|dot| (dot.x, dot.y, dot.r)).collect()
        };
        for state in OrbState::ALL {
            let first = layout(drawn(state, 34., 0., &inks));
            for step in 1..60 {
                let t = f64::from(step) * 0.1;
                assert_eq!(
                    layout(drawn(state, 34., t, &inks)),
                    first,
                    "{state:?} at {t} s"
                );
            }
        }
    }

    fn leds(drawn: &Prims) -> Vec<&Dot> {
        drawn.dots.iter().filter(|dot| dot.z == 0.).collect()
    }

    #[test]
    fn row_slots_light_a_five_by_five_grid_and_the_feed_a_seven_by_seven() {
        let inks = Inks::from_theme(&derive_theme(&DEFAULT_APPEARANCE));
        for (slot, cells) in [(14., 25), (18., 25), (20., 25), (24., 49), (34., 49)] {
            assert_eq!(
                leds(&drawn(OrbState::Working, slot, 1.3, &inks)).len(),
                cells,
                "{slot} px"
            );
        }
    }

    #[test]
    fn small_slots_draw_a_question_as_attention_and_the_feed_draws_its_own_question() {
        let inks = Inks::from_theme(&derive_theme(&DEFAULT_APPEARANCE));
        for t in [0.1, 0.6, 1.1] {
            let pose = |state, slot| {
                leds(&drawn(state, slot, t, &inks))
                    .iter()
                    .map(|dot| dot.a)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                pose(OrbState::Question, 14.),
                pose(OrbState::Attention, 14.)
            );
            assert_ne!(
                pose(OrbState::Question, 34.),
                pose(OrbState::Attention, 34.)
            );
        }
    }

    #[test]
    fn vivid_status_lights_working_leds_in_the_working_blue_and_plain_in_the_text_ink() {
        let theme = derive_theme(&DEFAULT_APPEARANCE);
        for (tinted, ink) in [(false, theme.text), (true, theme.working)] {
            let inks = Inks::for_theme(&theme, tinted);
            let ink = ink.to_rgb();
            let frame = drawn(OrbState::Working, 14., 1.3, &inks);
            let cool = leds(&frame)
                .into_iter()
                .filter(|dot| dot.ink == ink)
                .count();
            assert!(cool > 0, "tinted {tinted}: no LED in {ink:?}");
        }
    }

    #[test]
    fn hot_leds_whiten_towards_white_and_unlit_leds_keep_a_faint_ground() {
        let theme = derive_theme(&DEFAULT_APPEARANCE);
        let inks = Inks::for_theme(&theme, true);
        let frame = drawn(OrbState::Attention, 34., 0.1, &inks);
        let ink = inks.of(OrbState::Attention);
        let leds = leds(&frame);
        assert!(leds.iter().any(|dot| dot.ink != ink && dot.ink.g > ink.g));
        assert!(leds.iter().any(|dot| (dot.a - FEED_OFF).abs() < 1e-9));
    }
}
