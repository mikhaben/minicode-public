use super::*;
use crate::settings::flow_tests::{Fixture, until};
use gpui::TestAppContext;
use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};

#[gpui::test]
fn open_files_share_serialized_stat_batches_and_the_same_mtime(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let faults = fixture.faults();
    let paths = (0..66)
        .map(|index| format!("/Users/demo/code/minicode/shared-file-watch-{index}.txt"))
        .collect::<Vec<_>>();
    for path in &paths {
        faults.call::<FilesWriteText>(WriteTextParams {
            path: path.clone(),
            content: "initial".into(),
            expected: None,
        });
    }
    let savers = cx.update(|cx| {
        let theme = derive_theme(&DEFAULT_APPEARANCE);
        let family = minicode_ui::font::mono_family(cx);
        let look = minicode_editor::EditorLook::minicode(&theme, family.clone(), family);
        paths
            .iter()
            .chain(std::iter::once(&paths[0]))
            .map(|path| {
                let editor = cx.new(|cx| Editor::new("initial", None, look.clone(), cx));
                cx.new(|cx| {
                    Saver::new(
                        fixture.machine.clone(),
                        path.clone(),
                        "initial",
                        editor,
                        SaveSettings::default(),
                        cx,
                    )
                })
            })
            .collect::<Vec<_>>()
    });
    until(cx, "every open file receives its first stat", |cx| {
        savers
            .iter()
            .all(|saver| saver.read(cx).disk_timer.is_some())
    });
    let calls = fixture.calls("files.stat");
    assert_eq!(calls.len(), 3, "one first read and two queued batches");
    assert_eq!(
        calls
            .iter()
            .map(|call| call["params"]["paths"]
                .as_array()
                .expect("stat request paths")
                .len())
            .collect::<Vec<_>>(),
        [1, 64, 2],
        "the daemon accepts at most 64 paths and one shared file is queued only once"
    );
    drop(savers);
}

#[gpui::test]
fn a_save_from_one_copy_of_a_file_reaches_its_other_open_copy(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let path = "/Users/demo/code/minicode/two-copies.txt".to_owned();
    fixture.faults().call::<FilesWriteText>(WriteTextParams {
        path: path.clone(),
        content: "initial\n".into(),
        expected: None,
    });
    let [(writer, writing), (reader, reading)] = cx.update(|cx| {
        let theme = derive_theme(&DEFAULT_APPEARANCE);
        let family = minicode_ui::font::mono_family(cx);
        let look = minicode_editor::EditorLook::minicode(&theme, family.clone(), family);
        [(), ()].map(|()| {
            let editor = cx.new(|cx| Editor::new("initial\n", None, look.clone(), cx));
            let saver = cx.new(|cx| {
                Saver::new(
                    fixture.machine.clone(),
                    path.clone(),
                    "initial\n",
                    editor.clone(),
                    SaveSettings::default(),
                    cx,
                )
            });
            (saver, editor)
        })
    });
    until(
        cx,
        "the first stat schedules a reload of both copies",
        |cx| {
            [&writer, &reader]
                .into_iter()
                .all(|saver| saver.read(cx).disk_reload_scheduled())
        },
    );
    cx.executor().advance_clock(DISK_RELOAD_DELAY);
    until(cx, "both copies finish opening", |cx| {
        [&writer, &reader]
            .into_iter()
            .all(|saver| saver.read(cx).reloading.is_none())
    });

    writing.update(cx, |editor, cx| {
        editor.update_model(cx, |model| {
            model.edit(
                vec![(0..0, "saved here\n".into())],
                minicode_editor::Selection::new(0, 0),
                minicode_editor::EditKind::Input,
            )
        })
    });
    writer.update(cx, |saver, cx| saver.save(false, cx));
    until(cx, "the first copy saves", |cx| {
        writer.read(cx).status() == &SaveStatus::Saved
    });
    until(cx, "saving schedules a reload of the other copy", |cx| {
        reader.read(cx).disk_reload_scheduled()
    });
    cx.executor().advance_clock(DISK_RELOAD_DELAY);
    until(cx, "the other copy shows the saved text", |cx| {
        reading.read(cx).model().text() == "saved here\ninitial\n"
    });
    drop(writer);
}
