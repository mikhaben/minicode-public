use super::*;

pub(crate) struct RetargetDraft {
    choice: Option<Start>,
    intent: DraftStart,
    input: Option<Draft>,
    draft_mode: bool,
}

pub fn load_start(
    machine: &Machine,
    project_id: impl Into<Option<String>>,
    cx: &mut gpui::App,
) -> Task<Result<(Option<Start>, HostModelCatalog), String>> {
    load_seeded_start(machine, project_id.into(), None, cx)
}

pub(super) fn load_seeded_start(
    machine: &Machine,
    project_id: Option<String>,
    seed: Option<Start>,
    cx: &mut App,
) -> Task<Result<(Option<Start>, HostModelCatalog), String>> {
    let settings = machine.request::<SettingsGet>(
        SettingsGetParams {
            keys: vec![
                SettingKey::ModelsDefaults,
                SettingKey::ModelsLastUsed,
                SettingKey::ModelsPickerHidden,
            ],
        },
        cx,
    );
    let catalogs = ModelCatalogs::shared(cx);
    let (changed, mut changes) = unbounded();
    let watch = cx.observe(&catalogs, move |_, _| {
        let _ = changed.unbounded_send(());
    });
    catalogs.update(cx, |catalogs, cx| match &project_id {
        Some(project_id) => catalogs.ensure_project(&machine.machines, &machine.id, project_id, cx),
        None => catalogs.ensure(&machine.machines, &machine.id, cx),
    });
    let machine_id = machine.id.clone();
    cx.spawn(async move |cx| {
        let _watch = watch;
        let catalog = loop {
            let settled = catalogs.read_with(cx, |catalogs, _| {
                catalogs
                    .state(&machine_id, project_id.as_deref())
                    .filter(|state| state.settled(&HARNESSES))
                    .map(|state| state.catalog.clone())
            });
            if let Some(catalog) = settled {
                break catalog;
            }
            if changes.next().await.is_none() {
                return Err("The model list stopped loading".to_owned());
            }
        };
        let settings = settings.await.map_err(problem)?;
        let (mut defaults, mut last_used, mut hidden) = (
            ModelDefaults::default(),
            LastUsedModel::default(),
            Vec::new(),
        );
        for value in settings.values {
            match value {
                SettingChange::ModelsDefaults(value) => defaults = value,
                SettingChange::ModelsLastUsed(value) => last_used = value,
                SettingChange::ModelsPickerHidden(value) => hidden = value,
                _ => {}
            }
        }
        if let Some(seed) = seed {
            defaults.default_harness = Some(seed.choice.harness);
            defaults
                .default_models
                .insert(seed.choice.harness, seed.choice.model);
            for harness in HARNESSES {
                let own = defaults
                    .default_model_settings
                    .remove(&harness)
                    .unwrap_or_default();
                let mut settings = seed.choice.model_settings.clone();
                if harness != seed.choice.harness {
                    settings.extend(own);
                }
                defaults.default_model_settings.insert(harness, settings);
            }
            defaults.runtime_mode = Some(seed.access);
        }
        start_or_failure(&defaults, &last_used, &hidden, catalog)
    })
}

impl NewSession {
    pub(crate) fn retarget_draft(&self, cx: &App) -> RetargetDraft {
        let composer = self.composer.read(cx);
        RetargetDraft {
            choice: self.start().cloned(),
            intent: composer.draft_start(),
            input: composer.draft(cx),
            draft_mode: composer.draft_selected(),
        }
    }

    pub(crate) fn restore_retarget(&mut self, state: RetargetDraft, cx: &mut Context<Self>) {
        self.seed_project(state.choice, cx);
        self.restore_start(state.intent, cx);
        if let Some(mut input) = state.input {
            input.workspace_preparation = Default::default();
            self.restore(input, cx);
        }
        if state.draft_mode {
            self.composer.update(cx, |composer, cx| {
                composer.set_draft_mode(true, cx);
            });
        }
    }

    pub(crate) fn snapshot(
        &self,
        id: &str,
    ) -> Option<minicode_app_client::rules::workspace_tabs::WorkspaceSessionStub> {
        use minicode_app_client::rules::workspace_tabs::WorkspaceSessionStub;
        if self.created.is_some() {
            return None;
        }
        let start = self.start();
        Some(WorkspaceSessionStub {
            id: id.to_owned(),
            pending_model_choice: start.is_none(),
            backend: None,
            cwd: self.cwd.clone(),
            harness: start.map_or(HarnessId::new("claude"), |s| s.choice.harness),
            model: start.map_or_else(String::new, |s| s.choice.model.clone()),
            model_settings: start.map_or_else(BTreeMap::new, |s| s.choice.model_settings.clone()),
            runtime_mode: start.map_or(RuntimeMode::Supervised, |s| s.access),
            title: "New chat".into(),
            inbox_ask: None,
            provider_session_id: None,
            branch: None,
            worktree_cwd: self.work_in.clone(),
            worktree_removed: false,
        })
    }

    pub(crate) fn restore_choice(
        &mut self,
        stub: &minicode_app_client::rules::workspace_tabs::WorkspaceSessionStub,
        cx: &mut Context<Self>,
    ) {
        if stub.pending_model_choice {
            return;
        }
        self.restore_model_choice(
            Start {
                choice: NewChatChoice {
                    harness: stub.harness,
                    model: stub.model.clone(),
                    model_settings: stub.model_settings.clone(),
                    fell_back: None,
                },
                access: stub.runtime_mode,
            },
            cx,
        );
    }

    pub(crate) fn restore_model_choice(&mut self, start: Start, cx: &mut Context<Self>) {
        self._loading = Task::ready(());
        self.set_choice(Choice::Ready(start), cx);
    }

    pub(crate) fn seed_project(&mut self, seed: Option<Start>, cx: &mut Context<Self>) {
        self.set_choice(Choice::Loading, cx);
        let start = load_seeded_start(&self.machine, self.project_id.clone(), seed, cx);
        self._loading = cx.spawn(async move |session, cx| {
            let choice = match start.await {
                Ok((Some(start), _)) => Choice::Ready(start),
                Ok((None, _)) => Choice::NoCli,
                Err(error) => Choice::Failed(error),
            };
            let _ = session.update(cx, |session, cx| session.set_choice(choice, cx));
        });
        cx.notify();
    }
}

pub(super) fn start_or_failure(
    defaults: &ModelDefaults,
    last_used: &LastUsedModel,
    hidden: &[HarnessId],
    catalog: HostModelCatalog,
) -> Result<(Option<Start>, HostModelCatalog), String> {
    match start_from(defaults, last_used, hidden, &catalog) {
        None if !catalog.errors.is_empty() => {
            Err(catalog.errors.into_values().next().unwrap_or_default())
        }
        start => Ok((start, catalog)),
    }
}
