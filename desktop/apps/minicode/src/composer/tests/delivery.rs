use super::*;
use minicode_ui::draft_files::Bytes;
use std::sync::Arc;

#[gpui::test]
fn a_file_added_after_a_held_send_stays_in_the_draft(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    let dir = tempfile::tempdir().expect("synthetic attachment folder");
    let file = DraftFile::from_path(&file_at(&dir, "late.txt")).expect("synthetic attachment");
    let composer = host.read_with(cx, |host, _| host.composer.clone());
    composer.update(cx, |input, cx| {
        input.await_connection(cx);
        input.set_text("Text only", cx);
        assert_eq!(input.primary_action(cx), ComposerPrimaryAction::Send);
        input.type_and_send("Text only", false, cx);
        assert_eq!(input.waiting_text(), Some("Text only"));
        input.add(vec![file], cx);
        assert_eq!(
            input.primary_action(cx),
            ComposerPrimaryAction::DisabledSend
        );
        input.session_loaded(true, None, cx);
        assert_eq!(input.field.read(cx).text(), "Text only");
        assert_eq!(input.files()[0].name, "late.txt");
        assert_eq!(
            input.file_notice(),
            Some("Check your draft before sending.")
        );
    });
    cx.run_until_parked();
    assert!(
        !events(&host, cx)
            .iter()
            .any(|event| matches!(event, ComposerEvent::Send { .. }))
    );
    composer.update(cx, |input, cx| input.type_and_send("Text only", false, cx));
    cx.run_until_parked();
    assert!(events(&host, cx).iter().any(|event| matches!(
        event,
        ComposerEvent::Send { text, attachments, .. }
            if text == "Text only" && attachments.len() == 1 && attachments[0].name == "late.txt"
    )));
}

#[gpui::test]
fn an_empty_authoritative_delivery_does_not_restore_unsent_files(cx: &mut TestAppContext) {
    let (host, cx) = open(None, cx);
    host.update(cx, |host, cx| {
        host.composer.update(cx, |composer, cx| {
            composer.set_text("Keep the text", cx);
            composer.add(
                vec![DraftFile::new(
                    Bytes::Held(Arc::new(b"local bytes".to_vec())),
                    "draft.txt",
                    Some("text/plain"),
                    11,
                )],
                cx,
            );
            let draft = composer.draft(cx).expect("unsent draft");
            composer.restore_snapshot(draft, &[], cx);
            let restored = composer.draft(cx).expect("reconciled text");
            assert_eq!(restored.text, "Keep the text");
            assert!(
                restored.files.is_empty(),
                "machine attachments remain authoritative"
            );
        })
    });
}
