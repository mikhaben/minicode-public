use std::rc::Rc;
use std::sync::Arc;

use futures::FutureExt;

pub mod clipboard;

use gpui::{
    AnyElement, App, AsyncApp, Context, Hsla, IntoElement, ParentElement, Role, SharedString,
    Styled, Window, div, prelude::*, px,
};
use minicode_connection::machines::MachineId;
use minicode_connection::minicode_protocol::auth::DeviceKind;
use minicode_connection::minicode_protocol::blobs::BlobsUpload;
use minicode_connection::minicode_protocol::sessions::Attachment;
use minicode_connection::minicode_protocol::workspace::{FilesReadBytes, ReadPurpose};
use minicode_theme::{RADIUS_DESKTOP, SHADOW_FLOAT, Theme};
use minicode_ui::draft_files::{self, Bytes, DraftFile, UPLOAD_FAILED};
use minicode_ui::file_icon::{file_type_icon, folder_type_icon};
use minicode_ui::focus::{Reachable, TracksButton, minicode_outline};
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::menu::picker::{PickerOption, picker_header, picker_option, picker_panel};
use minicode_ui::tooltip::tooltip;

use crate::composer::FOLDER_NEEDS_LOCAL;
use crate::files::row_drag::DraggedFile;
use crate::machine::Machine;
use minicode_ui::a11y::Named;
use minicode_ui::type_scale::{PX_11, PX_12, TextStep, TypeScaled};

pub const ADD_FILES: &str = "Add files or choose a mode";
pub const ADD_TO_MESSAGE: &str = "Add to message";
pub const UPLOAD_FILE: &str = "Upload file";
pub const FROM_A_PHONE: &str = "From a phone";
const ORIGIN_ICON: f32 = 12.;
pub const UPLOAD_FILE_DETAIL: &str = "Attach files or images";
pub const DROP_FILES: &str = "Drop files to attach";
pub const PLUS_WIDTH: f32 = 250.;
pub const PLUS_VIEWPORT_MARGIN: f32 = 6.;
const CHIPS_GAP: f32 = 6.;
const CHIPS_PAD_X: f32 = 12.;
const CHIPS_PAD_TOP: f32 = 8.;
const CHIP_GAP: f32 = 6.;
const CHIP_PAD_Y: f32 = 2.;
const CHIP_PAD_X: f32 = 4.;
const CHIP_ICON_BOX: f32 = 20.;
const CHIP_ICON: f32 = 16.;
const CHIP_TEXT: TextStep = PX_11;
const CHIP_NAME_MAX: f32 = 140.;
const THUMB: f32 = 36.;
const REMOVE: f32 = 16.;
const REMOVE_ON_THUMB: f32 = 20.;
const REMOVE_OFFSET: f32 = -4.;
const REMOVE_ICON: f32 = 12.;
const TOOL_SIZE: f32 = 32.;
const TOOL_ICON: f32 = 17.;
const NOTICE_TEXT: TextStep = PX_12;
const DROP_TEXT: TextStep = PX_12;
const DROP_LINE_ALPHA: f32 = 0.6;
const DROP_FILL_ALPHA: f32 = 0.08;

pub type FileAction = Rc<dyn Fn(&DraftFile, &mut Window, &mut App)>;

pub fn remote_folder(machine: &Machine, files: &[DraftFile]) -> Option<String> {
    if machine.id == MachineId::local() {
        return None;
    }
    files
        .iter()
        .find(|file| file.is_folder() && file.backend_attachment().is_none())
        .map(|folder| {
            format!(
                "{FOLDER_NEEDS_LOCAL}: {}. Attach individual files instead.",
                folder.name
            )
        })
}

pub fn add_files<T: 'static>(
    files: &mut Vec<DraftFile>,
    incoming: Vec<DraftFile>,
    local: bool,
    cx: &mut Context<T>,
    held: impl Fn(&mut T) -> &mut Vec<DraftFile> + Clone + 'static,
    failed: fn(&mut T, String),
) -> Option<String> {
    let receiving: Vec<_> = incoming
        .iter()
        .filter_map(|file| match &file.bytes {
            Bytes::Deferred { read, .. } => Some((file.id.clone(), read.clone())),
            _ => None,
        })
        .collect();
    let decoding: Vec<_> = incoming
        .iter()
        .filter(|file| file.photo.is_none())
        .filter_map(|file| Some((file.id.clone(), draft_files::decode_photo(file, cx)?)))
        .collect();
    let (next, warning) = draft_files::add(files, incoming, local);
    *files = next;
    for (id, read) in receiving {
        let held = held.clone();
        cx.spawn(async move |owner, cx| {
            let result = read.await;
            let _ = owner.update(cx, |owner, cx| {
                let files = held(owner);
                let Some(index) = files.iter().position(|file| file.id == id) else {
                    return;
                };
                match result {
                    Ok(bytes) => {
                        files[index].size = bytes.len() as u64;
                    }
                    Err(error) => {
                        files.remove(index);
                        failed(owner, error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    for (id, decoding) in decoding {
        let held = held.clone();
        cx.spawn(async move |owner, cx| {
            if let Some(photo) = decoding.await {
                let _ = owner.update(cx, |owner, cx| {
                    if let Some(file) = held(owner).iter_mut().find(|file| file.id == id) {
                        file.photo = Some(photo);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    warning
}

pub fn explorer_file(file: &DraggedFile, cx: &mut App) -> Option<DraftFile> {
    if let Some(paths) = file.local_paths() {
        return paths
            .paths()
            .first()
            .and_then(|path| DraftFile::from_entry(path));
    }
    let source = file.machine.clone();
    let path = file.path.clone();
    let key = crate::scope::Scope {
        env: Some(source.id.0.clone()),
    }
    .path(&path);
    let name = file.name.clone();
    let read = cx
        .spawn(async move |cx| {
            let bytes = minicode_app_client::rules::file_bytes::read_file_bytes(
                &path,
                ReadPurpose::Attach,
                None,
                |params| Some(cx.update(|cx| source.request::<FilesReadBytes>(params, cx))),
            )
            .await
            .expect("a remote attachment request")
            .map_err(|error| format!("Could not attach {name}: {error}"))?;
            if let Some(error) = minicode_app_client::rules::attachments::attachment_size_error([(
                name.as_str(),
                bytes.len() as u64,
            )]) {
                return Err(error);
            }
            Ok(Arc::new(bytes))
        })
        .shared();
    Some(DraftFile::new(
        Bytes::Deferred { path: key, read },
        &file.name,
        None,
        0,
    ))
}

pub fn pasted(cx: &App) -> (Vec<DraftFile>, Option<String>) {
    let Some(item) = cx.read_from_clipboard() else {
        return (Vec::new(), None);
    };
    if let Some((text, files)) = draft_files::clipboard::pasted_message(&item) {
        return (files, Some(text));
    }
    let files = item
        .entries()
        .iter()
        .flat_map(|entry| match entry {
            gpui::ClipboardEntry::ExternalPaths(paths) => dropped_files(paths),
            gpui::ClipboardEntry::Image(image) => vec![DraftFile::from_image(image)],
            gpui::ClipboardEntry::String(_) => Vec::new(),
        })
        .collect();
    (files, None)
}

pub fn dropped_files(paths: &gpui::ExternalPaths) -> Vec<DraftFile> {
    paths
        .paths()
        .iter()
        .filter_map(|path| DraftFile::from_entry(path))
        .collect()
}

pub fn pick_files<T: 'static>(
    cx: &mut Context<T>,
    picked: fn(&mut T, Vec<DraftFile>, &mut Context<T>),
) {
    let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: true,
        directories: true,
        multiple: true,
        prompt: None,
    });
    cx.spawn(async move |owner, cx| {
        let Ok(Ok(Some(paths))) = paths.await else {
            return;
        };
        let _ = owner.update(cx, |owner, cx| {
            let files = paths
                .iter()
                .filter_map(|path| DraftFile::from_entry(path))
                .collect();
            picked(owner, files, cx)
        });
    })
    .detach();
}

pub async fn send_files(
    machine: Machine,
    files: Vec<DraftFile>,
    cx: &mut AsyncApp,
) -> Result<Vec<Attachment>, String> {
    let local = machine.id == MachineId::local();
    let mut attachments = Vec::with_capacity(files.len());
    for file in files {
        let sent = draft_files::prepare(file, local, cx, |params, cx| {
            machine.request::<BlobsUpload>(params, cx)
        })
        .await;
        attachments.push(sent.map_err(|error| format!("{UPLOAD_FAILED}: {error}"))?);
    }
    Ok(attachments)
}

fn remove_button(
    file: &DraftFile,
    theme: &Theme,
    remove: &FileAction,
    enabled: bool,
) -> AnyElement {
    let on_thumb = file.photo.is_some();
    let label = SharedString::from(format!("Remove {}", file.name));
    let selector = format!("composer-remove-{}", file.name);
    let (gone, remove) = (file.clone(), remove.clone());
    let (strong, ink) = (theme.fill_strong, theme.text);
    let group = SharedString::from(format!("remove-{}", file.id));
    div()
        .id(group.clone())
        .group(group.clone())
        .debug_selector(move || selector.clone())
        .named(Role::Button, label)
        .tooltip(tooltip("Remove"))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(RADIUS_DESKTOP.pill)
        .when(on_thumb, |button| {
            button
                .absolute()
                .top(px(REMOVE_OFFSET))
                .right(px(REMOVE_OFFSET))
                .size(px(REMOVE_ON_THUMB))
                .bg(theme.fill_strong)
                .shadow(vec![SHADOW_FLOAT])
        })
        .when(!on_thumb, |button| button.size(px(REMOVE)))
        .when(enabled, |button| {
            button
                .hover(move |button| button.bg(strong))
                .cursor_pointer()
                .reachable(minicode_outline(theme))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    remove(&gone, window, cx)
                })
        })
        .child(
            Icon::new(
                HugeIcon::X,
                px(REMOVE_ICON),
                if on_thumb {
                    theme.text_secondary
                } else {
                    theme.text_faint
                },
            )
            .group_hover_color(group, ink),
        )
        .into_any_element()
}

pub fn chip(
    file: &DraftFile,
    theme: &Theme,
    open: &FileAction,
    remove: Option<&FileAction>,
    enabled: bool,
) -> AnyElement {
    let title = file
        .local_path()
        .and_then(|path| path.to_str())
        .unwrap_or(&file.name)
        .to_owned();
    let selector = format!("composer-file-{}", file.name);
    let frame = div()
        .id(SharedString::from(format!("draft-file-{}", file.id)))
        .debug_selector(move || selector.clone())
        .relative()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(CHIP_GAP))
        .rounded(RADIUS_DESKTOP.sm)
        .tooltip(tooltip(title));
    if let Some(photo) = &file.photo {
        let (shown, open) = (file.clone(), open.clone());
        let label = SharedString::from(format!("Open {} full screen", file.name));
        return frame
            .child(
                div()
                    .id("open")
                    .named(Role::Button, label.clone())
                    .flex_none()
                    .size(px(THUMB))
                    .rounded(RADIUS_DESKTOP.md)
                    .overflow_hidden()
                    .when(enabled, |button| {
                        button
                            .cursor_pointer()
                            .reachable(minicode_outline(theme))
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                open(&shown, window, cx)
                            })
                    })
                    .child(
                        minicode_ui::photos::decoded_img(photo.image.clone())
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover),
                    ),
            )
            .children(origin_mark(file, theme))
            .children(remove.map(|remove| remove_button(file, theme, remove, enabled)))
            .into_any_element();
    }
    let icon = if file.is_folder() {
        folder_type_icon(&file.name, px(CHIP_ICON))
    } else {
        file_type_icon(&file.name, px(CHIP_ICON))
    };
    frame
        .bg(theme.fill_control)
        .py(px(CHIP_PAD_Y))
        .px(px(CHIP_PAD_X))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(CHIP_ICON_BOX))
                .child(icon),
        )
        .child(
            div()
                .min_w_0()
                .max_w(px(CHIP_NAME_MAX))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_step(CHIP_TEXT)
                .line_height(CHIP_TEXT.px())
                .text_color(theme.text_secondary)
                .child(file.name.clone()),
        )
        .children(origin_mark(file, theme))
        .children(remove.map(|remove| remove_button(file, theme, remove, enabled)))
        .into_any_element()
}

fn origin_mark(file: &DraftFile, theme: &Theme) -> Option<AnyElement> {
    file.backend_attachment()
        .and_then(|attachment| attachment.origin.as_ref())
        .filter(|origin| origin.kind == DeviceKind::Mobile)
        .map(|_| {
            div()
                .id("from-a-phone")
                .flex_none()
                .named(Role::Image, FROM_A_PHONE)
                .child(Icon::new(
                    HugeIcon::Smartphone,
                    px(ORIGIN_ICON),
                    theme.text_tertiary,
                ))
                .into_any_element()
        })
}

pub fn chips(
    files: &[DraftFile],
    theme: &Theme,
    open: &FileAction,
    remove: &FileAction,
    enabled: bool,
) -> Option<AnyElement> {
    (!files.is_empty()).then(|| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(CHIPS_GAP))
            .px(px(CHIPS_PAD_X))
            .pt(px(CHIPS_PAD_TOP))
            .children(
                files
                    .iter()
                    .map(|file| chip(file, theme, open, Some(remove), enabled)),
            )
            .into_any_element()
    })
}

pub fn notice(text: Option<&str>, theme: &Theme) -> Option<AnyElement> {
    text.map(|text| {
        div()
            .id("composer-file-notice")
            .debug_selector(|| "composer-file-notice".to_owned())
            .role(Role::Alert)
            .px(px(CHIPS_PAD_X))
            .pt(px(CHIPS_PAD_TOP))
            .text_step(NOTICE_TEXT)
            .text_color(theme.failed)
            .child(text.to_owned())
            .into_any_element()
    })
}

pub fn plus_button(
    open: bool,
    focus: &minicode_ui::focus::ButtonFocus,
    window: &Window,
    theme: &Theme,
    cx: &App,
    toggle: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let ring = focus
        .is_focus_visible(window)
        .then(|| minicode_ui::focus::ring(RADIUS_DESKTOP.pill, px(0.), theme.accent));
    let ink = if open {
        theme.text
    } else {
        theme.text_tertiary
    };
    let (hover_fill, hover_ink) = (theme.fill_control, theme.text);
    div()
        .id("composer-plus")
        .debug_selector(|| "composer-plus".to_owned())
        .named(Role::Button, ADD_FILES)
        .children(minicode_ui::locator::locator(
            cx,
            minicode_ui::locator::Target::Press,
            Some("composer-plus".into()),
            ADD_FILES.into(),
        ))
        .tooltip(tooltip(ADD_FILES))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(TOOL_SIZE))
        .rounded_full()
        .when(open, |button| button.bg(hover_fill))
        .hover(move |button| button.bg(hover_fill))
        .track_button(focus)
        .children(ring)
        .on_click(move |_, window, cx| toggle(window, cx))
        .child(
            Icon::new(HugeIcon::Plus, px(TOOL_ICON), ink)
                .group_hover_color("composer-plus", hover_ink),
        )
        .group("composer-plus")
}

pub struct PlusRow {
    pub id: &'static str,
    pub icon: HugeIcon,
    pub icon_ink: Hsla,
    pub label: &'static str,
    pub detail: &'static str,
    pub checked: bool,
}

pub fn plus_row(
    row: PlusRow,
    theme: &Theme,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let id = row.id;
    picker_option(
        id,
        Role::MenuItem,
        PickerOption {
            icon: row.icon.into(),
            icon_ink: row.icon_ink,
            label: row.label.into(),
            label_ink: theme.text,
            detail: Some(row.detail.into()),
            checked: row.checked,
            state: minicode_ui::menu::picker::PickerRowState::Idle,
        },
        theme,
    )
    .debug_selector(move || id.to_owned())
    .reachable(minicode_outline(theme))
    .on_click(move |_, window, cx| run(window, cx))
    .into_any_element()
}

pub fn plus_menu(
    theme: &Theme,
    upload: impl Fn(&mut Window, &mut App) + 'static,
    modes: Vec<AnyElement>,
) -> AnyElement {
    let file = PlusRow {
        id: "composer-upload-file",
        icon: HugeIcon::FilePlus,
        icon_ink: theme.text,
        label: UPLOAD_FILE,
        detail: UPLOAD_FILE_DETAIL,
        checked: false,
    };
    picker_panel()
        .debug_selector(|| "composer-plus-menu".to_owned())
        .child(picker_header(ADD_TO_MESSAGE, theme))
        .child(plus_row(file, theme, upload))
        .children(modes)
        .into_any_element()
}

pub const SESSION_DROP: &str = "session-drop";

pub fn drop_zone(
    theme: &Theme,
    radius: gpui::Pixels,
    outset: gpui::Pixels,
    dropped: impl Fn(&gpui::ExternalPaths, &mut Window, &mut App) + 'static,
    dropped_row: impl Fn(&DraggedFile, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (line, fill) = (
        theme.accent.opacity(DROP_LINE_ALPHA),
        theme.accent.opacity(DROP_FILL_ALPHA),
    );
    div()
        .id("composer-drop")
        .debug_selector(|| "composer-drop".to_owned())
        .absolute()
        .top(-outset)
        .left(-outset)
        .right(-outset)
        .bottom(-outset)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .border_1()
        .border_color(gpui::transparent_black())
        .opacity(0.)
        .text_step(DROP_TEXT)
        .text_color(theme.text_secondary)
        .drag_over::<gpui::ExternalPaths>(move |zone, _, _, _| {
            zone.opacity(1.).border_color(line).bg(fill)
        })
        .drag_over::<DraggedFile>(move |zone, _, _, _| zone.opacity(1.).border_color(line).bg(fill))
        .group_drag_over::<gpui::ExternalPaths>(SESSION_DROP, move |zone| {
            zone.opacity(1.).border_color(line).bg(fill)
        })
        .group_drag_over::<DraggedFile>(SESSION_DROP, move |zone| {
            zone.opacity(1.).border_color(line).bg(fill)
        })
        .on_drop(move |paths: &gpui::ExternalPaths, window, cx| dropped(paths, window, cx))
        .on_drop(move |file: &DraggedFile, window, cx| dropped_row(file, window, cx))
        .child(DROP_FILES)
}
