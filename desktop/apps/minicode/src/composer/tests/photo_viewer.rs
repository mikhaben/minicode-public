use super::*;
use minicode_ui::draft_files::Bytes;

#[gpui::test]
fn a_jpeg_named_png_from_the_picker_has_a_clickable_preview(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    let composer = composer(&host, cx);
    let dir = tempfile::tempdir().expect("synthetic attachment directory");
    let path = dir.path().join("Screenshot.png");
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        12,
        6,
        image::Rgb([30, 90, 180]),
    ))
    .save_with_format(&path, image::ImageFormat::Jpeg)
    .expect("JPEG with a PNG filename");
    composer.update(cx, |composer, cx| composer.pick(cx));
    cx.simulate_path_prompt_response(|_| Some(vec![path]));
    crate::settings::flow_tests::until(cx, "decoded picker attachment", |cx| {
        composer
            .read(cx)
            .files
            .first()
            .is_some_and(|file| file.photo.is_some())
    });
    minicode_launch::testing::render_frame(cx);
    crate::settings::view::control_tests::click_role(
        cx,
        "Button",
        "Open Screenshot.png full screen",
    );
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("viewer-image").is_some(),
        "click opens full-screen image"
    );
    cx.simulate_keystrokes("escape");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(composer.read_with(cx, |composer, _| composer.viewing.is_none()));
}

fn shot(cx: &mut VisualTestContext) -> DraftFile {
    let pixels = crate::settings::background_pixels::png_bytes(image::RgbaImage::new(2, 2))
        .expect("a synthetic png");
    let photo = cx.update(|_, cx| {
        minicode_ui::photos::decoded_image(
            minicode_app_client::rules::blobs::Blob {
                name: "shot.png".into(),
                mime_type: "image/png".into(),
                size: pixels.len() as u64,
                bytes: pixels.clone(),
            },
            cx.svg_renderer(),
        )
        .expect("a decoded photo")
    });
    let mut file = DraftFile::new(
        Bytes::Held(std::sync::Arc::new(pixels.clone())),
        "shot.png",
        Some("image/png"),
        pixels.len() as u64,
    );
    file.photo = Some(photo);
    file
}

#[gpui::test]
fn escape_closes_an_attached_photos_preview_while_the_chat_idles_or_works(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    let composer = composer(&host, cx);
    let file = shot(cx);
    for busy in [false, true] {
        follow(&host, busy, serde_json::json!({}), cx);
        cx.update(|window, cx| {
            composer.update(cx, |composer, cx| {
                composer.files = vec![file.clone()];
                composer.open_photo(&file, window, cx);
            })
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("viewer-image").is_some(),
            "the preview opens"
        );
        cx.simulate_keystrokes("escape");
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert!(
            composer.read_with(cx, |composer, _| composer.viewing.is_none()),
            "Escape closes the preview when busy is {busy}"
        );
    }
}
