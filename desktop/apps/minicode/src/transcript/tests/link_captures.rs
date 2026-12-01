use super::*;
use crate::link_preview::LinkMeta;
use minicode_launch::headless::Capture;

struct Panel {
    chat: Entity<Host>,
    width: f32,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(minicode_ui::theme(cx).bg)
            .p(px(24.))
            .child(div().w(px(self.width)).h_full().child(self.chat.clone()))
    }
}

#[test]
#[ignore = "off-screen chat link examples; set LINK_CAPTURE_OUT"]
fn capture_inline_link_examples() {
    let runtime = minicode_connection::runtime().expect("synthetic runtime");
    let out =
        std::path::PathBuf::from(std::env::var_os("LINK_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("capture directory");
    let user = "Please check these accounts https://x.com/MiaAI_lab, https://x.com/0xSero and compare them.\n\nSocial https://facebook.com/example https://instagram.com/example https://reddit.com/r/rust\n\nDocs https://platform.openai.com/docs https://docs.anthropic.com/start https://huggingface.co/docs\n\nMore https://apple.com https://meta.com https://mistral.ai https://midjourney.com\n\nOther https://example.invalid/page";
    let reply = "These are separate links: [Mia on X](https://x.com/MiaAI_lab), [0xSero on X](https://x.com/0xSero).\n\nSocial https://facebook.com/example https://instagram.com/example https://reddit.com/r/rust\n\nDocs [OpenAI](https://platform.openai.com/docs), [Anthropic](https://docs.anthropic.com/start), [Hugging Face](https://huggingface.co/docs).\n\n[Apple](https://apple.com), [Meta](https://meta.com), [Mistral](https://mistral.ai), [Midjourney](https://midjourney.com), [GitHub](https://github.com/example).\n\nUnknown https://example.invalid/page\n\nCode stays code: `https://x.com/not-a-link`.";
    for (name, width, lightness) in [("wide", 900., 9), ("narrow", 560., 30)] {
        let handle = runtime.handle().clone();
        let mut capture = Capture::new(minicode_ui::IconAssets);
        let theme = derive_theme(&minicode_theme::Appearance {
            lightness,
            ..DEFAULT_APPEARANCE
        });
        capture.app().update(|cx| {
            cx.set_global(theme);
            cx.set_reduce_motion(true);
            minicode_ui::screenshot::enter_capture_mode(cx);
        });
        capture.open(gpui::WindowAppearance::Dark, move |_, cx| {
            let mut transcript = Transcript::default();
            transcript.sync(&session(json!([
                {"role":"user","id":"u1","text":format!("{user}\n\nWork https://example.invalid/spec then https://github.com/synthetic/repo/pull/42 and https://github.com/synthetic/repo/pull/42")},
                {"role":"assistant","id":"a1","text":reply}
            ])));
            let machine = crate::machine::Machine {
                machines: cx.new(|_| minicode_connection::machines::Machines::new(handle, crate::app::client_options())),
                id: minicode_connection::machines::MachineId("synthetic".into()),
            };
            let url = "https://github.com/synthetic/repo/pull/42";
            let preview = cx.new(|cx| crate::link_preview::GithubPreview::new(
                minicode_display::github::parse_github_work_item_url(url).expect("work item"),
                "/synthetic".into(), machine, crate::link_preview::StatusReads::default(), cx,
            ));
            transcript.set_github_link(url.into(), preview);
            for (url, title) in [
                ("https://x.com/MiaAI_lab", "Mia (@MiaAI_lab) on X"),
                ("https://x.com/0xSero", "0xSero on X"),
            ] {
                transcript.set_link(
                    url.into(),
                    LinkMeta {
                        title: Some(title.into()),
                        ..Default::default()
                    },
                );
            }
            let chat = cx.new(|_| Host {
                transcript,
                seen: Rc::new(Seen::default()),
                ticked: None,
                approvals: Vec::new(),
                editing: false,
                drafts: Vec::new(),
                notes: Vec::new(),
                opened: Vec::new(),
                native_ticked: HashMap::new(),
                photos_opened: Vec::new(),
                user_accent: false,
                history: false,
                theme,
                notes_enabled: true,
                find: None,
            });
            Panel { chat, width }
        });
        capture.settle("chat links");
        capture.save_png(&out.join(format!("chat-links-{name}.png")));
    }
}
