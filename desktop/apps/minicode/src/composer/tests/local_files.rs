use super::*;

#[gpui::test]
async fn a_large_local_file_attaches_and_sends_by_path(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("recording.mov");
    std::fs::File::create(&path)
        .expect("a synthetic recording")
        .set_len(35_688_973)
        .expect("recording size from the reported failure");
    let composer = composer(&host, cx);
    for entry in ["picker", "drop", "paste"] {
        match entry {
            "picker" => {
                composer.update(cx, |composer, cx| composer.pick(cx));
                cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
            }
            "drop" => {
                let position = cx
                    .debug_bounds("composer-drop")
                    .expect("drop zone")
                    .center();
                cx.simulate_event(FileDropEvent::Entered {
                    position,
                    paths: ExternalPaths(vec![path.clone()].into()),
                });
                cx.simulate_event(FileDropEvent::Submit { position });
            }
            _ => {
                cx.write_to_clipboard(gpui::ClipboardItem {
                    entries: vec![gpui::ClipboardEntry::ExternalPaths(ExternalPaths(
                        vec![path.clone()].into(),
                    ))],
                });
                cx.simulate_keystrokes("cmd-v");
            }
        }
        cx.run_until_parked();
        composer.read_with(cx, |composer, _| {
            assert_eq!(composer.file_notice, None, "{entry}");
            assert_eq!(composer.files.len(), 1, "{entry}");
            assert_eq!(
                composer.files[0].local_path(),
                Some(path.as_path()),
                "{entry}"
            );
        });
        if entry != "paste" {
            composer.update(cx, |composer, cx| {
                let id = composer.files[0].id.clone();
                composer.remove_file(&id, cx);
            });
            cx.run_until_parked();
        }
    }
    let (machine, files, notice) = composer.read_with(cx, |composer, _| {
        (
            composer.machine.clone(),
            composer.files.clone(),
            composer.file_notice.clone(),
        )
    });
    assert_eq!(notice, None);
    assert_eq!(files.len(), 1);
    let sent = crate::composer_files::send_files(machine, files, &mut cx.to_async())
        .await
        .expect("local attachment needs no connected upload service");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].path.as_deref(), path.to_str());
    assert_eq!(sent[0].blob_id, None);
    assert_eq!(sent[0].size, 35_688_973);
}

#[gpui::test]
fn a_large_file_for_a_remote_machine_keeps_the_upload_refusal(cx: &mut TestAppContext) {
    let (host, cx) = open_on(None, MachineId("remote".into()), cx);
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("recording.mov");
    std::fs::File::create(&path)
        .expect("file")
        .set_len(35_688_973)
        .expect("size");
    let composer = composer(&host, cx);
    composer.update(cx, |composer, cx| {
        composer.add(
            crate::composer_files::dropped_files(&ExternalPaths(vec![path].into())),
            cx,
        )
    });
    composer.read_with(cx, |composer, _| {
        assert!(composer.files.is_empty());
        assert_eq!(composer.file_notice.as_deref(), Some("Attached 0 of 1 files; blob_upload_bytes=20971520, asked for 35688973 (recording.mov)."));
    });
}
