use super::*;
use crate::composer::cards::{CardActions, card};
use crate::composer_files::FileAction;
use minicode_connection::minicode_protocol::sessions::{Attachment, AttachmentKind};
use minicode_ui::draft_files::DraftFile;

const FILES_GAP: f32 = 8.;
const FILES_BELOW: f32 = 8.;

pub(super) fn sent_photo_blob(attachment: &Attachment) -> Option<&str> {
    let blob = attachment.blob_id.as_deref()?;
    (attachment.kind == AttachmentKind::Image
        && attachment.size <= minicode_app_client::rules::attachments::MAX_ATTACHMENT_BYTES)
        .then_some(blob)
}

pub(super) fn sent_photo_key(attachment: &Attachment) -> Option<String> {
    if attachment.kind != AttachmentKind::Image
        || attachment.size > minicode_app_client::rules::attachments::MAX_ATTACHMENT_BYTES
    {
        return None;
    }
    attachment
        .blob_id
        .clone()
        .or_else(|| attachment.path.as_ref().map(|path| format!("path:{path}")))
}

impl Transcript {
    pub(super) fn sent_files(
        &self,
        id: &str,
        attachments: &[Attachment],
        above_text: bool,
        paint: &Paint,
    ) -> AnyElement {
        let theme = paint.theme;
        let open_photo = paint.actions.open_photo.clone();
        let open: FileAction = Rc::new(move |file: &DraftFile, window, cx| {
            if let Some(photo) = &file.photo {
                open_photo(photo.clone(), file.name.clone(), window, cx);
            }
        });
        let selector = format!("{id}-files");
        div()
            .debug_selector(move || selector.clone())
            .flex()
            .flex_wrap()
            .gap(px(FILES_GAP))
            .when(above_text, |row| row.mb(px(FILES_BELOW)))
            .children(attachments.iter().enumerate().map(|(index, attachment)| {
                let mut file = DraftFile::from_attachment(attachment.clone());
                file.id = format!("{id}-{index}");
                file.photo =
                    sent_photo_key(attachment).and_then(|key| match self.images.get(&key) {
                        Some(ImageLoad::Ready(photo)) => Some(photo.clone()),
                        _ => None,
                    });
                SentCard {
                    file,
                    theme: *theme,
                    open: open.clone(),
                }
            }))
            .into_any_element()
    }
}

#[derive(IntoElement)]
struct SentCard {
    file: DraftFile,
    theme: Theme,
    open: FileAction,
}

impl RenderOnce for SentCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let actions = CardActions {
            open: &self.open,
            remove: None,
            enabled: true,
        };
        card(&self.file, None, &self.theme, &actions, window, cx)
    }
}
