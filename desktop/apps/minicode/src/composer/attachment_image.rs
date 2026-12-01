use super::*;
use gpui::AsyncApp;
use minicode_app_client::rules::{
    attachments::{MAX_ATTACHMENT_BYTES, attachment_size_error},
    blobs::{Blob, read_blob},
    file_bytes::read_file_bytes,
};
use minicode_connection::minicode_protocol::{
    blobs::BlobsRead,
    sessions::AttachmentKind,
    workspace::{FilesReadBytes, ReadPurpose},
};
use minicode_ui::{draft_files::attachment_key, photos::decoded_image};

pub(crate) async fn read_attachment_image(
    machine: Machine,
    file: Attachment,
    cx: &AsyncApp,
) -> Result<Decoded, String> {
    if let Some(error) = attachment_size_error([(file.name.as_str(), file.size)]) {
        return Err(error);
    }
    let blob = if let Some(id) = &file.blob_id {
        read_blob(id, Some(file.size), MAX_ATTACHMENT_BYTES, |params| {
            Some(cx.update(|cx| machine.request::<BlobsRead>(params, cx)))
        })
        .await
        .expect("a blob page request")?
    } else {
        let path = file
            .path
            .as_deref()
            .ok_or_else(|| format!("{} has no blob or path to read", file.name))?;
        let bytes = read_file_bytes(path, ReadPurpose::Attach, None, |params| {
            Some(cx.update(|cx| machine.request::<FilesReadBytes>(params, cx)))
        })
        .await
        .expect("a file chunk request")?;
        Blob {
            name: file.name,
            mime_type: file.mime_type,
            size: bytes.len() as u64,
            bytes,
        }
    };
    let svg = cx.update(|cx| cx.svg_renderer());
    cx.background_spawn(async move { decoded_image(blob, svg) })
        .await
}

impl Composer {
    pub(super) fn hydrate_recalled_photos(&mut self, cx: &mut Context<Self>) {
        let missing: Vec<Attachment> = self
            .files
            .iter()
            .filter(|file| file.photo.is_none())
            .filter_map(|file| file.backend_attachment())
            .filter(|attachment| attachment.kind == AttachmentKind::Image)
            .cloned()
            .collect();
        for attachment in missing {
            let Some(key) = attachment_key(&attachment) else {
                continue;
            };
            let machine = self.machine.clone();
            cx.spawn(async move |composer, cx| {
                let Ok(photo) = read_attachment_image(machine, attachment, cx).await else {
                    return;
                };
                let _ = composer.update(cx, |composer, cx| {
                    for file in &mut composer.files {
                        let same = file.backend_attachment().and_then(attachment_key);
                        if file.photo.is_none() && same.as_ref() == Some(&key) {
                            file.photo = Some(photo.clone());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
