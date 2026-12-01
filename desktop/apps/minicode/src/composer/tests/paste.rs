use super::*;

#[gpui::test]
fn copied_message_metadata_pastes_text_and_embedded_files_together(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    composer(&host, cx).update(cx, |composer, cx| {
        composer.set_text("left old", cx);
        composer
            .field
            .update(cx, |field, cx| field.select_range(5..8, cx));
    });
    cx.write_to_clipboard(gpui::ClipboardItem::new_string_with_json_metadata(
        "Message".into(),
        serde_json::json!({"text":"Message", "minicodeFiles":[
            {"name":"restored.txt", "mimeType":"text/plain", "bytes":[104,105]}
        ]}),
    ));
    cx.simulate_keystrokes("cmd-v");
    composer(&host, cx).read_with(cx, |composer, cx| {
        assert_eq!(composer.files().len(), 1, "metadata files join the draft");
        assert_eq!(&**composer.files()[0].read().expect("held file"), b"hi");
        assert_eq!(composer.draft(cx).expect("draft").text, "left Message");
    });
}

#[gpui::test]
fn a_folder_copied_in_the_file_manager_pastes_as_a_folder_attachment(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let folder = dir.path().join("assets");
    std::fs::create_dir(&folder).expect("a synthetic folder");
    let file = file_at(&dir, "notes.txt");
    cx.write_to_clipboard(gpui::ClipboardItem {
        entries: vec![gpui::ClipboardEntry::ExternalPaths(ExternalPaths(
            vec![folder, file].into(),
        ))],
    });
    cx.simulate_keystrokes("cmd-v");
    let names: Vec<(String, bool)> = composer(&host, cx).read_with(cx, |composer, _| {
        composer
            .files()
            .iter()
            .map(|file| (file.name.clone(), file.is_folder()))
            .collect()
    });
    assert_eq!(
        names,
        [("assets".to_owned(), true), ("notes.txt".to_owned(), false)]
    );
}
