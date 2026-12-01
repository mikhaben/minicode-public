use std::collections::{BTreeMap, HashMap};

use gpui::Context;
use minicode_app_client::rules::paths::path_key;
use serde::{Deserialize, Serialize};

use super::*;
use crate::device::{DeviceSettings, WriteFailure};
use crate::listing::Priorities;
use crate::rail::{Card, Section};
use crate::sessions::SessionList;
use minicode_app_client::rules::session_list::{SessionPlaces, idle_rank};

pub const SESSION_ORDER: &str = "minicode.sessionOrder";
const EVERY_PROJECT: &str = "*";

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Placement {
    sorts_at: f64,
    updated_at: i64,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct SessionOrder(BTreeMap<String, BTreeMap<String, Placement>>);

impl SessionOrder {
    pub fn load(settings: &DeviceSettings) -> Self {
        settings
            .get(SESSION_ORDER)
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, settings: &mut DeviceSettings) -> Result<(), WriteFailure> {
        let raw = serde_json::to_string(self).map_err(|error| {
            WriteFailure::other(format!("Saving session order failed: {error}"))
        })?;
        settings.set(SESSION_ORDER, &raw)
    }

    fn held(&self, scope: &str, card: &Card) -> Option<f64> {
        self.0
            .get(scope)?
            .get(&card.id)
            .filter(|placement| card.updated_at <= placement.updated_at)
            .map(|placement| placement.sorts_at)
    }

    fn apply(
        &self,
        scope: &str,
        cards: &mut [Card],
        bands: &Priorities,
        rank: impl Fn(&Card) -> i64,
    ) {
        if !self.0.contains_key(scope) {
            return;
        }
        let mut slots_by_band = BTreeMap::<u8, Vec<usize>>::new();
        for (index, card) in cards.iter().enumerate() {
            if let Some(&band) = bands.get(&card.id) {
                slots_by_band.entry(band).or_default().push(index);
            }
        }
        for slots in slots_by_band.into_values() {
            let mut moved = Vec::new();
            let mut rest = Vec::new();
            for &index in &slots {
                let card = cards[index].clone();
                match self.held(scope, &card) {
                    Some(sorts_at) => moved.push((sorts_at, card)),
                    None => rest.push((rank(&card) as f64, card)),
                }
            }
            if moved.is_empty() {
                continue;
            }
            moved.sort_by(|left, right| right.0.total_cmp(&left.0));
            let mut moved = moved.into_iter().peekable();
            let mut merged = Vec::with_capacity(slots.len());
            for (at, card) in rest {
                while let Some((_, held)) = moved.next_if(|(sorts_at, _)| *sorts_at > at) {
                    merged.push(held);
                }
                merged.push(card);
            }
            merged.extend(moved.map(|(_, card)| card));
            for (index, card) in slots.into_iter().zip(merged) {
                cards[index] = card;
            }
        }
    }

    fn place(
        &mut self,
        scope: &str,
        source: &Card,
        shown: &[String],
        order: &[String],
        sorts_at: impl Fn(&str) -> Option<f64>,
    ) -> bool {
        if order == shown || order.len() != shown.len() {
            return false;
        }
        let Some(at) = order.iter().position(|id| *id == source.id) else {
            return false;
        };
        let above = at.checked_sub(1).and_then(|index| sorts_at(&order[index]));
        let below = order.get(at + 1).and_then(|id| sorts_at(id));
        let sorts_at = match (above, below) {
            (Some(above), Some(below)) => (above + below) / 2.,
            (Some(above), None) => above - 1.,
            (None, Some(below)) => below + 1.,
            (None, None) => return false,
        };
        self.0.entry(scope.to_owned()).or_default().insert(
            source.id.clone(),
            Placement {
                sorts_at,
                updated_at: source.updated_at,
            },
        );
        true
    }

    fn prune(&mut self, sessions: &SessionList) -> bool {
        let before = self.0.clone();
        self.0.retain(|path, placements| {
            let repository = serde_json::from_str::<Vec<String>>(path)
                .ok()
                .filter(|key| key.len() == 2 && key[0] == "repository")
                .map(|key| key[1].clone());
            let live = sessions
                .projects()
                .iter()
                .filter(|project| {
                    path == EVERY_PROJECT || path_key(&project.cwd) == path || repository.is_some()
                })
                .flat_map(|project| &project.rows)
                .map(|row| (row.id.as_str(), row.updated_at))
                .collect::<HashMap<_, _>>();
            placements.retain(|id, placement| {
                live.get(id.as_str())
                    .is_some_and(|&updated_at| updated_at <= placement.updated_at)
            });
            !placements.is_empty()
        });
        self.0 != before
    }
}

struct Slot {
    project: String,
    card: Card,
}

fn rank(places: &SessionPlaces, card: &Card, now: i64) -> i64 {
    idle_rank(
        places.get(&crate::listing::order_key(&card.id)),
        card.updated_at,
        now,
    )
}

fn orders_section(sort: SessionSort, section: &str) -> bool {
    match sort {
        SessionSort::Project => section.starts_with("project:") || section == "flat",
        SessionSort::Priority => section == "priority" || section.starts_with("bucket:"),
    }
}

fn order_scope<'a>(sort: SessionSort, section: &'a str, cwd: &'a str) -> &'a str {
    match sort {
        SessionSort::Project => section
            .strip_prefix("project:")
            .filter(|key| key.starts_with("[\"repository\","))
            .unwrap_or_else(|| path_key(cwd)),
        SessionSort::Priority => EVERY_PROJECT,
    }
}

impl Workspace {
    pub(in crate::workspace) fn apply_session_order(
        &mut self,
        sections: &mut [Section],
        bands: Priorities,
        places: &SessionPlaces,
        now: i64,
        cx: &mut Context<Self>,
    ) {
        self.projects.session_bands = bands;
        if self.sessions.is_loaded()
            && self.load_failures.is_empty()
            && self.projects.session_order.prune(&self.sessions)
        {
            self.save_session_order(cx);
        }
        let sort = self.narrow.sort;
        for section in sections
            .iter_mut()
            .filter(|section| orders_section(sort, &section.key))
        {
            let Some(scope) = section
                .cards
                .first()
                .map(|card| order_scope(sort, &section.key, &card.cwd).to_owned())
            else {
                continue;
            };
            self.projects.session_order.apply(
                &scope,
                &mut section.cards,
                &self.projects.session_bands,
                |card| rank(places, card, now),
            );
        }
    }

    fn session_slot(&self, id: &str) -> Option<Slot> {
        let sort = self.narrow.sort;
        self.rail_items
            .iter()
            .find_map(|item| match (&item.key, &item.item) {
                (RailKey::Session { section, .. }, Item::Session(card))
                    if card.id == id && orders_section(sort, section) && !card.pinned =>
                {
                    self.projects.session_bands.contains_key(id).then(|| Slot {
                        project: order_scope(sort, section, &card.cwd).to_owned(),
                        card: (**card).clone(),
                    })
                }
                _ => None,
            })
    }

    pub(super) fn manually_orders_session(&self, id: &str) -> bool {
        self.session_slot(id).is_some()
    }

    pub(super) fn reorder_band(
        &mut self,
        source: &str,
        shown: &[String],
        order: &[String],
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut slot) = self.session_slot(source) else {
            return false;
        };
        if let Some(latest) = self.sessions.rows().find(|row| row.id == source) {
            slot.card.updated_at = slot.card.updated_at.max(latest.updated_at);
        }
        let now = crate::workspace::unix_ms();
        let cards = self
            .rail_items
            .iter()
            .filter_map(|item| match &item.item {
                Item::Session(card) if shown.contains(&card.id) => Some((card.id.as_str(), card)),
                _ => None,
            })
            .collect::<HashMap<_, _>>();
        let order_now = &self.projects.session_order;
        let moment = |id: &str| {
            let card = cards.get(id)?;
            Some(
                order_now
                    .held(&slot.project, card)
                    .unwrap_or(rank(&self.places, card, now) as f64),
            )
        };
        let mut session_order = order_now.clone();
        if !session_order.place(&slot.project, &slot.card, shown, order, moment) {
            return false;
        }
        self.projects.session_order = session_order;
        self.save_session_order(cx);
        self.refresh_rail(cx);
        true
    }

    fn save_session_order(&mut self, cx: &mut Context<Self>) {
        let saved = self.projects.session_order.save(&mut self.settings);
        self.device_saved(saved, cx);
    }
}
