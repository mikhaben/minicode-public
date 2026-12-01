use std::collections::HashMap;

use gpui::{Context, Entity, Subscription};
use minicode_app_client::rules::app_search::{self as search, AppSearchHit, AutomationHit};
use minicode_app_client::rules::file_ranking::fuzzy_match;
use minicode_connection::leases::{Lease, Leases};
use minicode_connection::minicode_protocol::automations::AutomationsTopic;
use minicode_ui::palette::PaletteIcon;

use super::{PaletteSearch, PaletteView, Picked, Row};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomationEntry {
    pub id: String,
    pub name: String,
    pub status: String,
}

pub(super) struct AutomationFeed {
    _lease: Lease,
    _observer: Subscription,
}

impl PaletteView {
    pub(super) fn follow_automations(&mut self, cx: &mut Context<Self>) -> AutomationFeed {
        let leases = Leases::<AutomationsTopic>::shared(cx);
        let machine = self.model.read(cx).machine.clone();
        let lease = leases.update(cx, |leases, cx| {
            leases.acquire(
                &machine.machines,
                &machine.id,
                String::new(),
                Default::default(),
                cx,
            )
        });
        let observer = cx.observe(&leases, |view, leases, cx| {
            view.take_automations(&leases, cx);
            view.refresh(cx);
        });
        self.take_automations(&leases, cx);
        AutomationFeed {
            _lease: lease,
            _observer: observer,
        }
    }

    fn take_automations(
        &mut self,
        leases: &Entity<Leases<AutomationsTopic>>,
        cx: &mut Context<Self>,
    ) {
        let machine = self.model.read(cx).machine.id.clone();
        let entries: Vec<AutomationEntry> = leases
            .read(cx)
            .state(&machine, "")
            .value()
            .into_iter()
            .flatten()
            .map(|automation| AutomationEntry {
                id: automation.definition.id.clone(),
                name: automation.definition.name.clone(),
                status: crate::automations::status_look(automation, cx).line,
            })
            .collect();
        if entries.is_empty() && self.scope == search::SearchScope::Automations {
            self.scope = search::SearchScope::All;
            self.header.update(cx, |header, cx| {
                header.scope = search::SearchScope::All;
                cx.notify();
            });
        }
        let has = !entries.is_empty();
        self.header.update(cx, |header, cx| {
            header.automations = has;
            cx.notify();
        });
        self.model
            .update(cx, |model, _| model.automations = entries);
    }
}

impl PaletteSearch {
    pub(super) fn automation_hits(
        &self,
        query: &str,
        rows: &mut HashMap<String, Row>,
        hits: &mut Vec<AppSearchHit>,
    ) {
        if query.is_empty() {
            return;
        }
        for automation in &self.automations {
            let Some(hit) = fuzzy_match(query, &automation.name) else {
                continue;
            };
            let id = format!("automation:{}", automation.id);
            rows.insert(
                id.clone(),
                Row {
                    label: automation.name.clone(),
                    detail: automation.status.clone(),
                    target: Picked::Automation(automation.id.clone()),
                    icon: PaletteIcon::Glyph(minicode_ui::icon::AUTOMATION_ICON.into()),
                },
            );
            hits.push(AppSearchHit::Automation(AutomationHit {
                id,
                automation_id: automation.id.clone(),
                name: automation.name.clone(),
                score: hit.score,
                positions: hit.positions,
            }));
        }
    }
}
