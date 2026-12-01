#![cfg(target_os = "macos")]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, AppContext, Context, HeadlessAppContext, IntoElement, ParentElement, Render,
    Rgba, Styled, Window, div, px, size,
};
use gpui_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
use image::RgbaImage;
use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};
use minicode_ui::icon::IconAssets;
use minicode_ui::orb::{DONE_LOOP, IDLE_CYCLE, Inks, OrbFamily, OrbState, SETTLED_AGE, orb_at};

const ROW: f32 = 14.;
const CELL: f32 = 24.;
const SCALE: f32 = 2.;
const MOMENTS: usize = 20;
const ROW_STATES: [OrbState; 7] = [
    OrbState::Working,
    OrbState::Sending,
    OrbState::Background,
    OrbState::Attention,
    OrbState::Question,
    OrbState::Error,
    OrbState::Done,
];
const SHARE_OF_WORKING_INK_BY_OWNER_RULING: f64 = 0.7;
const BACKGROUND_POSE_AWAITS_OWNER_DECISION: [(OrbFamily, OrbState); 1] =
    [(OrbFamily::Rings, OrbState::Background)];

fn inks() -> Inks {
    Inks::from_theme(&derive_theme(&DEFAULT_APPEARANCE))
}

fn moment(state: OrbState, at: usize) -> (f64, f64) {
    if state == OrbState::Done {
        let age = DONE_LOOP * at as f64 / MOMENTS as f64;
        return (age, age);
    }
    let t = IDLE_CYCLE * (at as f64 + 0.5) / MOMENTS as f64;
    (t, t + SETTLED_AGE)
}

struct Sheet(Rc<Cell<usize>>);

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = self.0.get();
        let ground = inks().ground;
        let cells = OrbFamily::ALL
            .into_iter()
            .enumerate()
            .flat_map(|(row, family)| {
                ROW_STATES
                    .into_iter()
                    .enumerate()
                    .map(move |(column, state)| (row, column, family, state))
            })
            .map(|(row, column, family, state)| {
                let (t, age) = moment(state, at);
                let inset = (CELL - ROW) / 2.;
                div()
                    .absolute()
                    .left(px(column as f32 * CELL + inset))
                    .top(px(row as f32 * CELL + inset))
                    .child(orb_at(family, state, px(ROW), t, age, inks()))
            })
            .collect::<Vec<_>>();
        div().size_full().relative().bg(ground).children(cells)
    }
}

fn coverage(pixel: [u8; 4], ground: Rgba, ink: Rgba) -> f64 {
    let ink = [
        ground.r + (ink.r - ground.r) * ink.a,
        ground.g + (ink.g - ground.g) * ink.a,
        ground.b + (ink.b - ground.b) * ink.a,
    ];
    let ground = [ground.r, ground.g, ground.b];
    let widest = (0..3)
        .max_by(|&a, &b| {
            (ink[a] - ground[a])
                .abs()
                .total_cmp(&(ink[b] - ground[b]).abs())
        })
        .unwrap_or(0);
    let drawn = f32::from(pixel[widest]) / 255.;
    f64::from(((drawn - ground[widest]) / (ink[widest] - ground[widest])).clamp(0., 1.))
}

fn mean_ink() -> Vec<(OrbFamily, OrbState, f64)> {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(AppleTextSystem::new()),
        Arc::new(IconAssets),
        || Ok(Some(Box::new(MetalHeadlessRenderer::new()))),
    );
    cx.allow_parking();
    cx.update(|cx| cx.set_global(derive_theme(&DEFAULT_APPEARANCE)));
    let at = Rc::new(Cell::new(0));
    let window: AnyWindowHandle = cx
        .open_window(
            size(
                px(CELL * ROW_STATES.len() as f32),
                px(CELL * OrbFamily::ALL.len() as f32),
            ),
            {
                let at = at.clone();
                move |_, cx| cx.new(|_| Sheet(at))
            },
        )
        .expect("headless legibility sheet")
        .into();
    let inks = inks();
    let mut totals = vec![0.; OrbFamily::ALL.len() * ROW_STATES.len()];
    for moment in 0..MOMENTS {
        at.set(moment);
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        })
        .expect("the legibility window is open");
        cx.run_until_parked();
        let image: RgbaImage = cx.capture_screenshot(window).expect("legibility frame");
        let side = (CELL * SCALE) as u32;
        for (row, _) in OrbFamily::ALL.iter().enumerate() {
            for (column, state) in ROW_STATES.iter().enumerate() {
                let (x0, y0) = (column as u32 * side, row as u32 * side);
                let ink = inks.of(*state);
                totals[row * ROW_STATES.len() + column] += (y0..y0 + side)
                    .flat_map(|y| (x0..x0 + side).map(move |x| (x, y)))
                    .map(|(x, y)| coverage(image.get_pixel(x, y).0, inks.ground, ink))
                    .sum::<f64>();
            }
        }
    }
    OrbFamily::ALL
        .into_iter()
        .enumerate()
        .flat_map(|(row, family)| {
            let totals = &totals;
            ROW_STATES
                .into_iter()
                .enumerate()
                .map(move |(column, state)| {
                    (
                        family,
                        state,
                        totals[row * ROW_STATES.len() + column] / MOMENTS as f64,
                    )
                })
        })
        .collect()
}

#[test]
fn every_row_state_draws_at_least_seventy_percent_of_its_styles_working_ink_at_14_px() {
    let measured = mean_ink();
    let mut table = String::new();
    let mut faint = Vec::new();
    for family in OrbFamily::ALL {
        let working = measured
            .iter()
            .find(|(f, s, _)| *f == family && *s == OrbState::Working)
            .map(|(_, _, ink)| *ink)
            .expect("Working is measured");
        let bar = SHARE_OF_WORKING_INK_BY_OWNER_RULING * working;
        for (_, state, ink) in measured.iter().filter(|(f, _, _)| *f == family) {
            let awaits_owner = BACKGROUND_POSE_AWAITS_OWNER_DECISION.contains(&(family, *state));
            let verdict = match (*ink >= bar, awaits_owner) {
                (true, _) => "pass",
                (false, true) => "fail, awaits the owner's Background decision",
                (false, false) => "fail",
            };
            table.push_str(&format!(
                "{family:?}\t{state:?}\t{ink:.1}\t{bar:.1}\t{verdict}\n"
            ));
            if *ink < bar && !awaits_owner {
                faint.push(format!(
                    "{family:?} {state:?} draws {ink:.1} px of ink per frame at 14 px, under the bar of {bar:.1} (70% of Working's {working:.1})"
                ));
            }
        }
    }
    eprint!("style\tstate\tmean ink px\tbar\tverdict\n{table}");
    if let Some(out) = std::env::var_os("ORB_LEGIBILITY_OUT") {
        std::fs::write(out, &table).expect("the legibility table saves");
    }
    assert!(faint.is_empty(), "{}", faint.join("\n"));
}
