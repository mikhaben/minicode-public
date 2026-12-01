use super::*;
use minicode_app_client::rules::blobs::{Blob, encode_base64};
use minicode_connection::minicode_protocol::blobs::{BlobUploadParams, BlobsUpload};
use minicode_connection::minicode_protocol::sessions::Attachment;
use minicode_ui::draft_files::DraftFile;

const SHOT: &str = "10000000-0000-4000-8000-000000000061";

fn pasted_shot(journey: &mut Journey) -> DraftFile {
    let bytes = crate::settings::background_pixels::png_bytes(image::RgbaImage::new(2, 2))
        .expect("synthetic PNG");
    journey.flow.call::<BlobsUpload>(BlobUploadParams {
        id: SHOT.into(),
        offset: 0,
        size: bytes.len() as u64,
        name: "shot.png".into(),
        mime_type: "image/png".into(),
        data: encode_base64(&bytes),
        app: None,
    });
    let attachment: Attachment = serde_json::from_value(serde_json::json!({
        "blobId": SHOT, "name": "shot.png", "mimeType": "image/png",
        "kind": "image", "size": bytes.len(), "origin": {"kind": "desktop"}
    }))
    .expect("a pasted image");
    let photo = journey.flow.cx.read(|cx| {
        minicode_ui::photos::decoded_image(
            Blob {
                name: "shot.png".into(),
                mime_type: "image/png".into(),
                size: bytes.len() as u64,
                bytes,
            },
            cx.svg_renderer(),
        )
        .expect("decoded synthetic image")
    });
    let mut file = DraftFile::from_attachment(attachment);
    file.photo = Some(photo);
    file
}

#[gpui::test]
fn undoing_a_new_chats_first_send_brings_its_pasted_image_back_with_a_preview(
    cx: &mut TestAppContext,
) {
    let mut journey = Journey::new(cx);
    journey
        .flow
        .workspace
        .update_in(journey.flow.cx, |workspace, window, cx| {
            workspace.new_session(None, window, cx)
        });
    let draft = journey
        .flow
        .workspace
        .read_with(journey.flow.cx, |workspace, _| {
            workspace.new_session_draft().cloned()
        })
        .expect("draft");
    journey.flow.until("the new chat is ready", |_, cx| {
        draft.read(cx).start().map(|_| ())
    });
    let shot = pasted_shot(&mut journey);
    let input = draft.read_with(journey.flow.cx, |draft, _| draft.composer().clone());
    input.update(journey.flow.cx, |input, cx| {
        input.add(vec![shot], cx);
        input.type_and_send("Look at this", false, cx);
    });
    journey
        .flow
        .until_sent_as("sessions.create", "Look at this");
    journey
        .flow
        .until("the created session opens", |workspace, _| {
            (workspace.new_session_draft().is_none() && workspace.open.is_some()).then_some(())
        });
    journey.held("Look at this");
    journey.click("composer-undo");
    journey.flow.until(
        "Undo brings the image back with its preview",
        |workspace, cx| {
            let draft = workspace.new_session_draft()?;
            let composer = draft.read(cx).composer().read(cx);
            let files = composer.files();
            (files.len() == 1
                && files[0]
                    .backend_attachment()
                    .and_then(|file| file.blob_id.as_deref())
                    == Some(SHOT)
                && files[0].photo.is_some())
            .then_some(())
        },
    );
}
