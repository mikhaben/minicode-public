use gpui::{AsyncApp, ClipboardItem};
use minicode_connection::minicode_protocol::{
    blobs::BlobsRead, sessions::Attachment, workspace::FilesReadBytes,
};

use crate::machine::Machine;

pub async fn copy_message(
    text: String,
    files: Vec<Attachment>,
    machine: Machine,
    cx: &AsyncApp,
) -> Result<ClipboardItem, String> {
    minicode_ui::draft_files::clipboard::copy_message(
        text,
        files,
        |params| cx.update(|cx| machine.request::<BlobsRead>(params, cx)),
        |params| cx.update(|cx| machine.request::<FilesReadBytes>(params, cx)),
    )
    .await
}
