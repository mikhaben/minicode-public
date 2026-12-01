use std::time::{Duration, Instant};

use gpui::{Bounds, point, px, size};
use minicode_theme::{Appearance, DEFAULT_APPEARANCE, Rgb, derive_theme};

use super::look::{colors, frost, limit_line};
use super::*;

fn pane() -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)))
}

fn rise(tide: &mut Tide, at: Instant, armed: bool) {
    assert!(tide.track(true, armed, pane(), at, Payload::default));
}

fn ms(at: Instant, millis: u64) -> Instant {
    at + Duration::from_millis(millis)
}

#[test]
fn a_custom_accent_recolours_the_horizon_glow_and_armed_input() {
    let stock = derive_theme(&DEFAULT_APPEARANCE);
    let custom = derive_theme(&Appearance {
        accent: Some(Rgb {
            r: 0xf5,
            g: 0x9e,
            b: 0x0b,
        }),
        ..DEFAULT_APPEARANCE
    });
    assert_ne!(stock.accent, custom.accent);
    for theme in [stock, custom] {
        let tide = colors(&theme, false);
        assert_eq!(tide.line_armed, theme.accent);
        assert_eq!(tide.ink_armed, theme.accent);
        for derived in [
            tide.line,
            tide.halo,
            tide.glow,
            tide.glow_armed,
            tide.rim_armed,
            tide.fill_armed,
            tide.edge_armed,
            tide.ring_armed,
            tide.lift_armed,
            tide.disc_armed,
        ] {
            assert_eq!(
                (derived.h, derived.s, derived.l),
                (theme.accent.h, theme.accent.s, theme.accent.l)
            );
        }
        assert_eq!(colors(&theme, true).line_armed, theme.failed);
    }
    assert_ne!(colors(&stock, false), colors(&custom, false));
}

#[test]
fn the_field_rises_arms_and_settles_on_the_mock_timings_then_stops_asking_for_frames() {
    let start = Instant::now();
    let mut tide = Tide::default();
    rise(&mut tide, start, false);
    assert_eq!(tide.stage(), Stage::Risen);
    let first = tide.frame(start, Pace::Full).expect("a rising frame");
    assert_eq!(
        (first.opacity, first.sink, first.dock.opacity),
        (0., RISE_FROM, 1.)
    );
    let risen = tide.frame(ms(start, 460), Pace::Full).expect("risen");
    assert_eq!(
        (risen.opacity, risen.sink, risen.dock.opacity),
        (1., 0., 0.)
    );
    assert!(risen.horizon < 1. && risen.moving);
    let open = tide.frame(ms(start, 680), Pace::Full).expect("open");
    assert_eq!((open.horizon, open.moving), (1., false));
    assert!(!tide.track(true, false, pane(), ms(start, 700), Payload::default));
    assert!(tide.track(true, true, pane(), ms(start, 1000), Payload::default));
    assert_eq!(tide.stage(), Stage::Armed);
    let crossed = tide.frame(ms(start, 1000), Pace::Full).expect("armed");
    assert_eq!((crossed.flash, crossed.armed), (1., true));
    let peak = tide.frame(ms(start, 1176), Pace::Full).expect("gulp peak");
    assert!((peak.gulp - GULP_PEAK).abs() < 1e-3, "{}", peak.gulp);
    let settled = tide
        .frame(ms(start, 1520), Pace::Full)
        .expect("armed and still");
    assert_eq!(
        (settled.flash, settled.gulp, settled.moving),
        (0., 1., false)
    );
    assert!(tide.drop_at(point(px(400.), px(500.)), ms(start, 1600)));
    assert_eq!(tide.stage(), Stage::Sinking { dropped: true });
    let leaving = tide.frame(ms(start, 1830), Pace::Full).expect("sinking");
    let gone = ease::THEME.at(0.5);
    assert!((leaving.opacity - (1. - gone)).abs() < 1e-3);
    assert!((leaving.sink - RISE_FROM * gone).abs() < 1e-3);
    assert!(tide.frame(ms(start, 2060), Pace::Full).is_none());
    assert_eq!(tide.stage(), Stage::Idle);
}

#[test]
fn entering_straight_over_the_target_rises_armed_without_a_horizon_flash() {
    let start = Instant::now();
    let mut tide = Tide::default();
    rise(&mut tide, start, true);
    assert_eq!(tide.stage(), Stage::Armed);
    let frame = tide.frame(ms(start, 10), Pace::Full).expect("rising armed");
    assert_eq!((frame.flash, frame.armed), (0., true));
}

#[test]
fn leaving_before_the_first_frame_does_not_flash_a_fully_visible_overlay() {
    let start = Instant::now();
    let mut tide = Tide::default();
    rise(&mut tide, start, false);
    assert!(tide.cancel(start));
    assert_eq!(
        tide.frame(start, Pace::Full).expect("exit frame").opacity,
        0.
    );
}

#[test]
fn a_drop_above_the_horizon_or_after_leaving_attaches_nothing_and_an_unrisen_pane_still_attaches() {
    let start = Instant::now();
    let mut tide = Tide::default();
    assert!(tide.drop_at(point(px(400.), px(100.)), start));
    rise(&mut tide, start, false);
    assert!(!tide.drop_at(point(px(400.), px(100.)), ms(start, 10)));
    assert_eq!(tide.stage(), Stage::Sinking { dropped: false });
    rise(&mut tide, ms(start, 20), false);
    assert!(tide.track(false, false, pane(), ms(start, 30), Payload::default));
    assert_eq!(tide.stage(), Stage::Sinking { dropped: false });
    assert!(!tide.drop_at(point(px(400.), px(500.)), ms(start, 40)));
}

#[test]
fn a_cancelled_field_sinks_back_the_way_it_rose_while_the_dock_returns() {
    let start = Instant::now();
    let mut tide = Tide::default();
    rise(&mut tide, start, true);
    let shown = tide.frame(ms(start, 680), Pace::Full).expect("shown");
    assert!(tide.cancel(ms(start, 700)));
    assert!(!tide.cancel(ms(start, 710)));
    let half = tide.frame(ms(start, 930), Pace::Full).expect("sinking");
    let gone = ease::THEME.at(0.5);
    assert!((half.opacity - (1. - gone)).abs() < 1e-3);
    assert!((half.sink - RISE_FROM * gone).abs() < 1e-3);
    assert!((half.horizon - (1. - gone)).abs() < 1e-3);
    assert_eq!(half.armed, shown.armed);
    assert_eq!(half.dock, Fade::SHOWN);
    assert!(tide.frame(ms(start, 1160), Pace::Full).is_none());
}

#[test]
fn the_frost_blur_fades_with_the_field_instead_of_vanishing_at_the_end() {
    assert_eq!(frost(1.).blur, px(12.));
    assert_eq!(frost(0.5).blur, px(6.));
    assert_eq!(frost(0.).blur, px(0.));
}

#[test]
fn reduced_motion_crossfades_every_state_without_rising_flashing_or_gulping() {
    let start = Instant::now();
    let mut tide = Tide::default();
    rise(&mut tide, start, false);
    let half = tide.frame(ms(start, 60), Pace::Reduced).expect("fading in");
    assert_eq!((half.opacity, half.sink, half.horizon), (0.5, 0., 1.));
    assert_eq!(half.dock.lower, 0.);
    assert!(tide.track(true, true, pane(), ms(start, 500), Payload::default));
    let armed = tide.frame(ms(start, 500), Pace::Reduced).expect("armed");
    assert_eq!(
        (armed.flash, armed.gulp, armed.armed, armed.moving),
        (0., 1., true, false)
    );
    assert!(tide.drop_at(point(px(400.), px(500.)), ms(start, 600)));
    let leaving = tide
        .frame(ms(start, 660), Pace::Reduced)
        .expect("fading out");
    assert_eq!(
        (leaving.opacity, leaving.sink, leaving.dock.lower),
        (0.5, 0., 0.)
    );
    assert!(tide.frame(ms(start, 720), Pace::Reduced).is_none());
}

#[test]
fn a_capture_draws_each_state_settled() {
    let start = Instant::now();
    let mut tide = Tide::default();
    rise(&mut tide, start, false);
    assert_eq!(tide.frame(start, Pace::Settled), Some(Frame::risen(false)));
    tide.cancel(start);
    assert!(tide.frame(start, Pace::Settled).is_none());
}

#[test]
fn the_refusal_names_the_shared_limit() {
    assert_eq!(limit_line(), "Limit 20 MB per file");
}

#[test]
fn a_refused_batch_still_reaches_the_intake_but_sinks_like_a_cancel() {
    let start = Instant::now();
    let mut tide = Tide::default();
    assert!(tide.track(true, true, pane(), start, || Payload {
        count: 1,
        single: Some("recording.mov".into()),
        refused: Some(("recording.mov".into(), 21 * 1024 * 1024)),
    }));
    assert!(tide.drop_at(point(px(400.), px(500.)), ms(start, 700)));
    assert_eq!(tide.stage(), Stage::Sinking { dropped: false });
}
