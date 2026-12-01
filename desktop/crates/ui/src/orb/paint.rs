use gpui::{Bounds, Hsla, Path, Pixels, Point, Rgba, Window, fill, point, px, size};

use super::pen::{Prims, Stroke};

const ALPHA_LEVELS: f32 = 32.;
const INVISIBLE: f32 = 1. / 255.;

type InkKey = ([u32; 3], u32);

fn ink_key(stroke: &Stroke) -> InkKey {
    let ink = stroke.ink;
    let level = (ink.a * stroke.a as f32 * ALPHA_LEVELS).round() as u32;
    ([ink.r.to_bits(), ink.g.to_bits(), ink.b.to_bits()], level)
}

fn key_ink((rgb, level): InkKey) -> Hsla {
    Hsla::from(Rgba {
        r: f32::from_bits(rgb[0]),
        g: f32::from_bits(rgb[1]),
        b: f32::from_bits(rgb[2]),
        a: level as f32 / ALPHA_LEVELS,
    })
}

fn quad(from: Point<Pixels>, to: Point<Pixels>, width: Pixels) -> [Point<Pixels>; 4] {
    let (dx, dy) = ((to.x - from.x).as_f32(), (to.y - from.y).as_f32());
    let length = dx.hypot(dy);
    let (ux, uy) = if length > f32::EPSILON {
        (dx / length, dy / length)
    } else {
        (1., 0.)
    };
    let half = width.as_f32() / 2.;
    let along = point(px(ux * half), px(uy * half));
    let across = point(px(-uy * half), px(ux * half));
    let (start, end) = (from - along, to + along);
    [start + across, end + across, end - across, start - across]
}

pub(super) fn square(bounds: Bounds<Pixels>, side: f64) -> Bounds<Pixels> {
    let side = px(side as f32);
    Bounds::centered_at(bounds.center(), size(side, side))
}

pub fn paint(prims: &Prims, order: &mut Vec<usize>, bounds: Bounds<Pixels>, window: &mut Window) {
    let side = bounds.size.width.min(bounds.size.height);
    let unit = side / prims.size as f32;
    let origin = bounds.center() - point(side / 2., side / 2.);
    let at = |x: f64, y: f64| origin + point(unit * x as f32, unit * y as f32);
    let strokes = &prims.strokes;
    order.clear();
    order.extend((0..strokes.len()).filter(|&i| ink_key(&strokes[i]).1 > 0));
    order.sort_unstable_by_key(|&i| ink_key(&strokes[i]));
    let full = (point(0., 1.), point(0., 1.), point(0., 1.));
    let fringe = px(1. / window.scale_factor());
    let mut run = order.as_slice();
    while let Some(&first) = run.first() {
        let key = ink_key(&strokes[first]);
        let len = run
            .iter()
            .take_while(|&&i| ink_key(&strokes[i]) == key)
            .count();
        let mut path: Option<Path<Pixels>> = None;
        for &i in &run[..len] {
            let stroke = &strokes[i];
            let corners = quad(
                at(stroke.x1, stroke.y1),
                at(stroke.x2, stroke.y2),
                unit * stroke.w as f32,
            );
            let path = path.get_or_insert_with(|| {
                let mut path = Path::new(corners[0]);
                path.vertices.reserve(len * 6);
                path
            });
            path.push_triangle((corners[0], corners[1], corners[2]), full);
            path.push_triangle((corners[0], corners[2], corners[3]), full);
        }
        if let Some(mut path) = path {
            path.bounds = path.bounds.dilate(fringe);
            window.paint_path(path, key_ink(key));
        }
        run = &run[len..];
    }
    let dots = &prims.dots;
    order.clear();
    order.extend((0..dots.len()).filter(|&i| dots[i].ink.a * dots[i].a as f32 >= INVISIBLE));
    order.sort_unstable_by(|&a, &b| dots[a].z.total_cmp(&dots[b].z));
    window.paint_layer(bounds, |window| {
        for &i in order.iter() {
            let dot = &dots[i];
            let radius = unit * dot.r as f32;
            let corner = at(dot.x, dot.y) - point(radius, radius);
            let ink = Hsla::from(Rgba {
                a: dot.ink.a * dot.a as f32,
                ..dot.ink
            });
            window.paint_quad(
                fill(Bounds::new(corner, size(radius * 2., radius * 2.)), ink).corner_radii(radius),
            );
        }
    });
}
