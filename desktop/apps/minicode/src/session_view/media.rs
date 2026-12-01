use super::*;

impl SessionView {
    pub(super) fn load_images(&mut self, cx: &mut Context<Self>) {
        for file in self.transcript.unloaded_path_images() {
            let key = format!("path:{}", file.path.as_deref().expect("a path image"));
            self.transcript.set_image(key.clone(), ImageLoad::Loading);
            let machine = self.machine.clone();
            cx.spawn(async move |view, cx| {
                let load = match crate::composer::attachment_image::read_attachment_image(
                    machine, file, cx,
                )
                .await
                {
                    Ok(image) => ImageLoad::Ready(image),
                    Err(error) => ImageLoad::Failed(error),
                };
                let _ = view.update(cx, |view, cx| {
                    view.transcript.set_image(key, load);
                    cx.notify();
                });
            })
            .detach();
        }
        let images = self
            .transcript
            .unloaded_images()
            .into_iter()
            .map(|(id, size)| (id, Some(size)))
            .chain(
                self.transcript
                    .unloaded_note_images()
                    .into_iter()
                    .map(|id| (id, None)),
            )
            .collect::<Vec<_>>();
        for (blob_id, size) in images {
            #[cfg(test)]
            gpui::frame_stats::count("image reads started");
            self.transcript
                .set_image(blob_id.clone(), ImageLoad::Loading);
            cx.spawn(async move |view, cx| {
                let read = read_blob(&blob_id, size, MAX_ATTACHMENT_BYTES, |params| {
                    view.update(cx, |view, cx| view.machine.request::<BlobsRead>(params, cx))
                        .ok()
                });
                let Some(read) = read.await else {
                    return;
                };
                let svg = cx.update(|cx| cx.svg_renderer());
                let decoded = match read {
                    Ok(blob) => {
                        cx.background_spawn(async move { decoded_image(blob, svg) })
                            .await
                    }
                    Err(error) => Err(error),
                };
                let load = match decoded {
                    Ok(image) => ImageLoad::Ready(image),
                    Err(error) => ImageLoad::Failed(error),
                };
                let _ = view.update(cx, |view, cx| {
                    view.transcript.set_image(blob_id, load);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn load_links(&mut self, cx: &mut Context<Self>) {
        for url in self.transcript.unloaded_links() {
            if let Some(linked) = minicode_display::github::parse_github_work_item_url(&url) {
                let cwd = self
                    .live
                    .value()
                    .map(|host| host.session.cwd.clone())
                    .unwrap_or_default();
                let reads = self.transcript.status_reads();
                let github = cx.new(|cx| {
                    crate::link_preview::GithubPreview::new(
                        linked,
                        cwd,
                        self.machine.clone(),
                        reads,
                        cx,
                    )
                });
                cx.observe(&github, |_, _, cx| cx.notify()).detach();
                self.transcript.set_github_link(url, github);
                continue;
            }
            let request = self
                .machine
                .request::<LinksPreview>(LinksPreviewParams { url: url.clone() }, cx);
            cx.spawn(async move |view, cx| {
                let preview = request.await.ok();
                let _ = view.update(cx, |view, cx| {
                    let meta = preview
                        .map(|preview| LinkMeta {
                            favicon: preview
                                .favicon_data_url
                                .as_deref()
                                .and_then(|data_url| decode_favicon(data_url, cx)),
                            title: preview.title,
                            github: None,
                        })
                        .unwrap_or_default();
                    view.transcript.set_link(url, meta);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn open_viewer(
        &mut self,
        image: Decoded,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.viewer_leave = None;
        self.viewer_opener = window.focused(cx);
        self.viewing = Some(Viewing {
            image,
            name,
            phase: Phase::Entering,
            since: cx.background_executor().now(),
        });
        self.viewer_focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewing) = &mut self.viewing else {
            return;
        };
        if viewing.phase == Phase::Leaving {
            return;
        }
        viewing.phase = Phase::Leaving;
        viewing.since = cx.background_executor().now();
        if let Some(opener) = self.viewer_opener.take() {
            window.focus(&opener, cx);
        }
        let leave = modal::transition(VIEWER_MOTION, cx);
        self.viewer_leave = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(leave).await;
            let _ = view.update(cx, |view, cx| {
                view.viewing = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}
