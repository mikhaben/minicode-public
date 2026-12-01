use super::*;

fn document_texts<'a>(
    turns: &'a [Turn],
    expanded: &HashSet<String>,
    phase_open: &HashMap<String, bool>,
) -> HashMap<String, &'a str> {
    let opened = |id: &str| expanded.contains(id) || phase_open.get(id) == Some(&true);
    let mut texts = HashMap::new();
    for turn in turns {
        let Turn::Agent(agent) = turn else {
            continue;
        };
        for block in &agent.blocks {
            match block.as_ref() {
                Block::Assistant(assistant) if !assistant.text.trim().is_empty() => {
                    texts.insert(assistant.id.clone(), assistant.text.as_str());
                }
                Block::Reasoning(reasoning) if opened(&reasoning.id) => {
                    texts.insert(reasoning.id.clone(), reasoning.text.as_str());
                }
                Block::Tool(tool) if is_subagent_block(block) => {
                    if let Some(report) = subagent_report(block) {
                        texts.insert(report_key(&tool.id), report);
                    }
                    let steps = tool.agent_run.iter().flat_map(|run| run.steps.iter());
                    for step in steps.filter(|step| step.kind != AgentStepKind::Tool) {
                        if opened(&step.id) {
                            texts.insert(step.id.clone(), step.text.as_str());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    texts
}

fn prepare_documents(
    documents: &mut HashMap<String, Document>,
    resources: &mut resources::Resources,
    texts: HashMap<String, &str>,
) {
    for (id, text) in texts {
        let document = documents.entry(id.clone()).or_default();
        if document.text() != text {
            document.set_text(text);
            resources.sync_document(&id, document);
            #[cfg(test)]
            {
                gpui::frame_stats::count("documents parsed");
                gpui::frame_stats::add("markdown parse bytes", document.last_parse_bytes() as u32);
            }
        }
    }
}

pub(super) fn sync_documents(
    documents: &mut HashMap<String, Document>,
    resources: &mut resources::Resources,
    turns: &Turns,
    expanded: &HashSet<String>,
    phase_open: &HashMap<String, bool>,
) {
    let texts = document_texts(turns.list(), expanded, phase_open);
    documents.retain(|id, _| texts.contains_key(id));
    resources.documents.retain(|id, _| texts.contains_key(id));
    prepare_documents(documents, resources, texts);
}

fn block_ids(turn: &Turn) -> impl Iterator<Item = &str> {
    let (user, blocks) = match turn {
        Turn::User(user) => (Some(user.block.id.as_str()), &[][..]),
        Turn::Agent(agent) => (None, agent.blocks.as_slice()),
    };
    user.into_iter()
        .chain(blocks.iter().map(|block| block.id()))
}

impl Transcript {
    pub fn sync(&mut self, host: &HostSession) {
        #[cfg(all(test, target_os = "macos"))]
        let mut timings = PreparationTimings::default();
        #[cfg(test)]
        gpui::frame_stats::add("transcript input blocks", host.session.blocks.len() as u32);
        let turns = group_turns(&host.session.blocks, &host.session, self.turns.as_ref())
            .with_sent_prompts(&self.sent_prompts, &self.promoted_drafts);
        let changes = turns.changes_since(self.turns.as_ref());
        let old = self
            .turns
            .as_ref()
            .map_or(&[][..], |turns| turns.list().as_slice());
        let old = &old[changes.old.clone()];
        let new = &turns.list()[changes.new.clone()];
        #[cfg(all(test, target_os = "macos"))]
        timings.record("transcript grouping us");
        let mut removed = HashMap::new();
        for turn in old {
            if let Turn::Agent(agent) = turn {
                if let Some(drawn) = self.drawn.remove(&agent.id) {
                    removed.insert(agent.id.as_str(), drawn);
                }
                self.running_turns.remove(&agent.id);
            }
        }
        for turn in new {
            if let Turn::Agent(agent) = turn {
                let signature = identity(turn);
                let drawn = removed
                    .remove(agent.id.as_str())
                    .filter(|drawn| drawn.signature == signature)
                    .unwrap_or_else(|| Rc::new(Drawn::of(agent, signature)));
                self.drawn.insert(agent.id.clone(), drawn);
                if agent.state == TurnViewState::Running {
                    self.running_turns.insert(agent.id.clone());
                }
            }
        }
        #[cfg(all(test, target_os = "macos"))]
        timings.record("transcript drawn us");
        self.cwd = Some(crate::session_review::work_cwd(host).to_owned());
        self.limited = host.session.usage_limit.is_some();
        self.session_id.clone_from(&host.session.id);
        self.editable = editable_turn(&host.session);
        if self.native_agents != host.session.native_agents {
            self.native_agents = host.session.native_agents.clone();
        }
        if self.running_turns.is_empty() {
            self.live.get_mut().clear();
            *self.arrivals.get_mut() = Arrivals::default();
        }
        self.resources.sync_turns(old, new, &changes);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("transcript metadata us");
        let texts = document_texts(new, &self.expanded, &self.phase_open);
        for id in document_texts(old, &self.expanded, &self.phase_open).keys() {
            if !texts.contains_key(id) {
                self.documents.remove(id);
                self.resources.documents.remove(id);
            }
        }
        #[cfg(test)]
        gpui::frame_stats::add("document turns visited", new.len() as u32);
        prepare_documents(&mut self.documents, &mut self.resources, texts);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("transcript documents us");
        let rows = new
            .iter()
            .flat_map(|turn| self.turn_rows(turn))
            .collect::<Vec<_>>();
        let old_rows = self.row_start(changes.old.start)..self.row_start(changes.old.end);
        let shifted = old_rows.len() != rows.len();
        self.feed.splice(old_rows, rows);
        for id in old.iter().flat_map(block_ids) {
            self.block_rows.remove(id);
        }
        self.index_rows(turns.list());
        #[cfg(all(test, target_os = "macos"))]
        timings.record("transcript rows us");
        let end = if shifted {
            turns.list().len()
        } else {
            changes.new.end
        };
        self.index_blocks(turns.list(), changes.new.start..end);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("transcript block index us");
        self.turns = Some(turns);
        if let Some(block_id) = self.reveal.take() {
            self.reveal_block(&block_id);
        }
    }
}
