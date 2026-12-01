use super::*;
use agent_requests::answered_elsewhere;

impl SessionView {
    pub fn request_actions(&self) -> Vec<Entity<RequestActions>> {
        self.requests
            .iter()
            .filter(|card| card.owner.is_none())
            .filter_map(|card| match &card.shown {
                Shown::Actions(actions) => Some(actions.clone()),
                Shown::Question(_) => None,
            })
            .collect()
    }

    pub fn question_forms(&self) -> Vec<Entity<QuestionForm>> {
        self.requests
            .iter()
            .filter(|card| card.owner.is_none())
            .filter_map(|card| match &card.shown {
                Shown::Question(form) => Some(form.clone()),
                Shown::Actions(_) => None,
            })
            .collect()
    }

    pub(super) fn sync_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut waiting: Vec<(Option<String>, TurnRequest)> = self
            .live
            .requests()
            .into_iter()
            .map(|request| (None, request))
            .collect();
        waiting.extend(self.agent_requests());
        let mut kept = std::mem::take(&mut self.requests);
        for (owner, request) in waiting {
            let card = match kept
                .iter()
                .position(|card| card.owner == owner && same_request(&card.request, &request))
            {
                Some(at) => {
                    let card = kept.remove(at);
                    match (&card.shown, &request) {
                        (Shown::Actions(actions), _) => actions
                            .update(cx, |actions, cx| actions.set_request(request.clone(), cx)),
                        (Shown::Question(form), TurnRequest::Question { question, .. }) => {
                            form.update(cx, |form, cx| form.set_prompt(question.clone(), cx))
                        }
                        (Shown::Question(_), TurnRequest::Approval(_)) => {}
                    }
                    RequestCard { request, ..card }
                }
                None => self.request_card(owner, request, window, cx),
            };
            if let (Some(owner), Shown::Question(form)) = (&card.owner, &card.shown) {
                let from = self.request_from(owner);
                form.update(cx, |form, cx| form.set_from(from, cx));
            }
            self.requests.push(card);
        }
    }

    fn request_card(
        &mut self,
        owner: Option<String>,
        request: TurnRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RequestCard {
        let answered = request.clone();
        let asker = owner.clone();
        if let TurnRequest::Question { question, .. } = &request {
            let docked = owner.is_none();
            let (pane, dock) = (self.pane_slot.clone(), self.dock_slot.clone());
            let (kinds, labels) = {
                let (_, kinds, labels) = self.composer.read(cx).vocabulary(cx);
                (kinds.clone(), labels.clone())
            };
            let form = cx.new(|cx| {
                let mut form = QuestionForm::new(question.clone(), pane, dock, cx);
                form.local_files =
                    self.machine.id == minicode_connection::machines::MachineId::local();
                form.set_vocabulary(kinds, labels, cx);
                if docked {
                    form.hand_drops_to_tide();
                }
                form
            });
            let events =
                cx.subscribe_in(
                    &form,
                    window,
                    move |view, _, event, window, cx| match event {
                        QuestionFormEvent::Answer(answer) => {
                            view.answer_question(asker.as_deref(), &answered, answer.clone(), cx)
                        }
                        QuestionFormEvent::KeepOpen => {
                            view.keep_question_open(asker.as_deref(), &answered, cx)
                        }
                        QuestionFormEvent::OpenPhoto(file) => view
                            .composer
                            .update(cx, |composer, cx| composer.show_photo(file, window, cx)),
                    },
                );
            return RequestCard {
                owner,
                request,
                shown: Shown::Question(form),
                _events: events,
            };
        }
        let look = RequestLook::minicode(theme(cx), RequestVariant::Compact);
        let actions = cx.new(|cx| RequestActions::new(request.clone(), look, window, cx));
        let events = cx.subscribe(&actions, move |view, _, event, cx| match event {
            RequestActionsEvent::Approve(decision) => {
                view.decide(asker.as_deref(), &answered, *decision, cx)
            }
            RequestActionsEvent::Answer(reply) => {
                view.answer(asker.as_deref(), &answered, reply.clone(), cx)
            }
        });
        RequestCard {
            owner,
            request,
            shown: Shown::Actions(actions),
            _events: events,
        }
    }

    pub(super) fn share_vocabulary(&mut self, cx: &mut Context<Self>) {
        let (generation, kinds, labels) = {
            let (generation, kinds, labels) = self.composer.read(cx).vocabulary(cx);
            if generation == self.vocabulary_shared {
                return;
            }
            (generation, kinds.clone(), labels.clone())
        };
        self.vocabulary_shared = generation;
        self.transcript
            .set_vocabulary(kinds.clone(), labels.clone());
        for form in self.question_forms() {
            form.update(cx, |form, cx| {
                form.set_vocabulary(kinds.clone(), labels.clone(), cx)
            });
        }
        cx.notify();
    }

    fn answer_question(
        &mut self,
        owner: Option<&str>,
        request: &TurnRequest,
        answer: QuestionAnswer<DraftFile>,
        cx: &mut Context<Self>,
    ) {
        if let Some(reply) = reply_without_files(&answer) {
            self.answer(owner, request, reply, cx);
            return;
        }
        self.replying(owner, request, true, cx);
        let (machine, request) = (self.machine.clone(), request.clone());
        let owner = owner.map(str::to_owned);
        cx.spawn(async move |view, cx| {
            let sent = upload_answer(machine, answer, cx).await;
            let _ = view.update(cx, |view, cx| match sent {
                Ok(reply) => view.answer(owner.as_deref(), &request, reply, cx),
                Err(error) => {
                    view.replying(owner.as_deref(), &request, false, cx);
                    view.request_failed(
                        owner.as_deref(),
                        format!("Answering the question failed: {error}"),
                        cx,
                    )
                }
            });
        })
        .detach();
    }

    fn asker_id(&self, owner: Option<&str>) -> String {
        owner.map_or_else(|| self.key.session_id.clone(), str::to_owned)
    }

    fn keep_question_open(
        &mut self,
        owner: Option<&str>,
        request: &TurnRequest,
        cx: &mut Context<Self>,
    ) {
        let TurnRequest::Question {
            run_id: Some(run_id),
            question,
        } = request
        else {
            return;
        };
        let kept = self.machine.request::<SessionsKeepQuestionOpen>(
            SessionKeepQuestionOpenParams {
                session_id: self.asker_id(owner),
                run_id: run_id.clone(),
                request_id: question.request_id.clone(),
                app: None,
            },
            cx,
        );
        let owner = owner.map(str::to_owned);
        cx.spawn(async move |view, cx| {
            if let Err(error) = kept.await {
                let _ = view.update(cx, |view, cx| {
                    view.request_failed(
                        owner.as_deref(),
                        format!("Keeping the question open failed: {error}"),
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    fn decide(
        &mut self,
        owner: Option<&str>,
        request: &TurnRequest,
        decision: ApprovalDecision,
        cx: &mut Context<Self>,
    ) {
        let answered = request;
        let TurnRequest::Approval(approval) = request else {
            return;
        };
        let Some(run_id) = approval.run_id.clone() else {
            self.problem(
                format!(
                    "Answering approval {} needs its turn's run, which the session has not sent",
                    approval.request_id.0
                ),
                cx,
            );
            return;
        };
        let request = self.machine.request::<SessionsApprove>(
            SessionApproveParams {
                session_id: self.asker_id(owner),
                run_id,
                request_id: approval.request_id.clone(),
                decision,
                app: None,
            },
            cx,
        );
        self.settle_request(
            owner,
            answered,
            request,
            "Answering the approval failed",
            cx,
        );
    }

    fn answer(
        &mut self,
        owner: Option<&str>,
        request: &TurnRequest,
        reply: QuestionReply,
        cx: &mut Context<Self>,
    ) {
        let answered = request;
        let TurnRequest::Question { run_id, question } = request else {
            return;
        };
        let Some(run_id) = run_id.clone() else {
            self.problem(
                format!(
                    "Answering question {} needs its turn's run, which the session has not sent",
                    question.request_id.0
                ),
                cx,
            );
            return;
        };
        let request = self.machine.request::<SessionsAnswer>(
            SessionAnswerParams {
                session_id: self.asker_id(owner),
                run_id,
                request_id: question.request_id.clone(),
                reply,
                app: None,
            },
            cx,
        );
        self.settle_request(
            owner,
            answered,
            request,
            "Answering the question failed",
            cx,
        );
    }

    fn replying(
        &self,
        owner: Option<&str>,
        request: &TurnRequest,
        pending: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = self
            .requests
            .iter()
            .find(|card| card.owner.as_deref() == owner && same_request(&card.request, request))
        {
            match &card.shown {
                Shown::Actions(actions) => {
                    actions.update(cx, |actions, cx| actions.set_pending(pending, cx))
                }
                Shown::Question(form) => form.update(cx, |form, cx| form.set_pending(pending, cx)),
            }
        }
    }

    fn settle_request(
        &mut self,
        owner: Option<&str>,
        answered: &TurnRequest,
        request: Task<Result<CommandReceipt, CommandError>>,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.replying(owner, answered, true, cx);
        if let Some(owner) = owner {
            self.agent_errors.remove(owner);
        }
        let answered = answered.clone();
        let owner = owner.map(str::to_owned);
        cx.spawn(async move |view, cx| {
            if let Err(error) = request.await {
                let _ = view.update(cx, |view, cx| {
                    view.replying(owner.as_deref(), &answered, false, cx);
                    match owner.as_deref() {
                        None => view.problem(format!("{failure}: {error}"), cx),
                        Some(_) if answered_elsewhere(&error) => {}
                        Some(owner) => view.request_failed(Some(owner), error.to_string(), cx),
                    }
                });
            }
        })
        .detach();
    }

    fn own_approval_preview(
        &self,
        request: &str,
        theme: &Theme,
        mono: &SharedString,
    ) -> Option<gpui::AnyElement> {
        let host = self.live.value()?;
        let block = host
            .session
            .blocks
            .iter()
            .find(|block| match block.as_ref() {
                minicode_connection::minicode_protocol::sessions::Block::Tool(tool) => tool
                    .approval
                    .as_ref()
                    .is_some_and(|approval| approval.request_id.0 == request),
                _ => false,
            })?;
        crate::transcript::approval_preview(request, block, &host.session.cwd, theme, mono)
    }

    pub(super) fn open_approvals(
        &self,
        theme: &Theme,
        mono: &SharedString,
    ) -> Vec<gpui::AnyElement> {
        self.requests
            .iter()
            .filter(|card| card.owner.is_none())
            .filter_map(|card| match (&card.request, &card.shown) {
                (TurnRequest::Approval(approval), Shown::Actions(actions)) => Some(
                    approval_card(
                        &approval.request_id.0,
                        approval.command.as_deref().unwrap_or(&approval.title),
                        actions.clone().into_any_element(),
                        None,
                        self.own_approval_preview(&approval.request_id.0, theme, mono),
                        theme,
                    )
                    .into_any_element(),
                ),
                _ => None,
            })
            .collect()
    }
}
