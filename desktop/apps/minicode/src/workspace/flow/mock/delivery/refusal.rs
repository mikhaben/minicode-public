use super::*;
use minicode_app_client::rules::blobs::{Blob, encode_base64};
use minicode_connection::minicode_protocol::blobs::{BlobUploadParams, BlobsUpload};
use minicode_connection::minicode_protocol::sessions::Attachment;
use minicode_ui::draft_files::DraftFile;
use transport::Outcome;

#[gpui::test]
fn a_definitive_refusal_restores_machine_attachments_and_the_image_preview(
    cx: &mut TestAppContext,
) {
    let mut journey = Journey::new(cx);
    let bytes = crate::settings::background_pixels::png_bytes(image::RgbaImage::new(2, 2))
        .expect("synthetic PNG");
    let id = "10000000-0000-4000-8000-000000000032";
    journey.flow.call::<BlobsUpload>(BlobUploadParams {
        id: id.into(),
        offset: 0,
        size: bytes.len() as u64,
        name: "refused.png".into(),
        mime_type: "image/png".into(),
        data: encode_base64(&bytes),
        app: None,
    });
    let attachments: Vec<Attachment> = serde_json::from_value(serde_json::json!([
        {
            "blobId": id, "name": "refused.png", "mimeType": "image/png",
            "kind": "image", "size": bytes.len(), "origin": {"kind": "desktop"}
        },
        {
            "path": "/srv/only-on-that-machine/refused.txt", "name": "refused.txt",
            "mimeType": "text/plain", "kind": "file", "size": 17,
            "origin": {"kind": "desktop"}
        }
    ]))
    .expect("machine attachment references");
    let photo = journey.flow.cx.read(|cx| {
        minicode_ui::photos::decoded_image(
            Blob {
                name: "refused.png".into(),
                mime_type: "image/png".into(),
                size: bytes.len() as u64,
                bytes,
            },
            cx.svg_renderer(),
        )
        .expect("decoded synthetic image")
    });
    let mut files: Vec<_> = attachments
        .iter()
        .cloned()
        .map(DraftFile::from_attachment)
        .collect();
    files[0].photo = Some(photo);
    let composer = journey.composer();
    composer.update(journey.flow.cx, |input, cx| input.add(files, cx));
    journey
        .transport
        .next("sessions.send", Outcome::Refuse { uncertain: false }, false);
    let raw = "  A refused message with files\n ";
    journey.type_text(raw);
    journey.click("composer-send");
    journey.flow.until(
        "the machine's refusal reaches the composer",
        |workspace, cx| {
            open_view(workspace)
                .read(cx)
                .error()
                .filter(|error| error.contains("cannot take this turn"))
                .map(|_| ())
        },
    );
    journey.restored(raw);
    composer.read_with(journey.flow.cx, |input, _| {
        assert_eq!(
            input.files().len(),
            2,
            "refusal must restore both machine references"
        );
        for (file, expected) in input.files().iter().zip(&attachments) {
            assert_eq!(file.backend_attachment(), Some(expected));
            assert!(
                file.local_path().is_none(),
                "a remote file must never become a local read"
            );
        }
        assert!(
            input.files()[0].photo.is_some(),
            "the restored image keeps its thumbnail"
        );
    });
    journey.click("composer-send");
    journey.held(raw);
    let calls = journey.calls("sessions.send");
    assert_eq!(calls.len(), 2);
    let expected = serde_json::to_value(&attachments).expect("attachments JSON");
    for call in calls {
        assert_eq!(call["params"]["attachments"], expected);
    }
    assert_eq!(
        journey.calls("blobs.upload").len(),
        1,
        "resending uses the existing blob"
    );
}
