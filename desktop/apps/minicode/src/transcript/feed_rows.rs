use std::ops::Range;

use super::*;

const FIT_SLACK: Pixels = px(1.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Whole,
    Item(usize),
    Tail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FeedRow {
    pub(super) turn: usize,
    pub(super) part: Part,
}

#[derive(Default)]
pub(super) struct TailFit {
    turn: String,
    split: bool,
}

pub(super) fn item_block_ids(item: &TurnItem) -> impl Iterator<Item = &str> {
    let blocks = match item {
        TurnItem::Block(block) => std::slice::from_ref(block),
        TurnItem::Activity(blocks) | TurnItem::Subagents(blocks) => blocks.as_slice(),
    };
    blocks.iter().map(|block| block.id())
}

impl Transcript {
    pub(super) fn row_start(&self, turn: usize) -> usize {
        self.turn_starts
            .get(turn)
            .copied()
            .unwrap_or(self.row_parts.len())
    }

    pub(super) fn feed_items(&self, agent: &AgentTurnView) -> Vec<usize> {
        let drawn = self.drawn_of(agent);
        let pick = simple::pick(agent, &drawn.items);
        (0..drawn.items.len())
            .filter(|at| pick.shows(*at, &drawn.items[*at]))
            .collect()
    }

    pub(super) fn turn_rows(&self, turn: &Turn) -> Vec<Row<String>> {
        let signature = identity(turn);
        match turn {
            Turn::User(_) => vec![Row {
                key: turn.id().to_owned(),
                signature,
            }],
            Turn::Agent(agent) => self
                .feed_items(agent)
                .into_iter()
                .map(|at| format!("{}#{at}", agent.id))
                .chain(std::iter::once(format!("{}#tail", agent.id)))
                .map(|key| Row { key, signature })
                .collect(),
        }
    }

    pub(super) fn index_rows(&mut self, turns: &[Turn]) {
        let mut starts = Vec::with_capacity(turns.len() + 1);
        let mut parts = Vec::with_capacity(self.feed.rows().len());
        for (turn, view) in turns.iter().enumerate() {
            starts.push(parts.len());
            match view {
                Turn::User(_) => parts.push(FeedRow {
                    turn,
                    part: Part::Whole,
                }),
                Turn::Agent(agent) => {
                    parts.extend(self.feed_items(agent).into_iter().map(|at| FeedRow {
                        turn,
                        part: Part::Item(at),
                    }));
                    parts.push(FeedRow {
                        turn,
                        part: Part::Tail,
                    });
                }
            }
        }
        starts.push(parts.len());
        self.turn_starts = starts;
        self.row_parts = parts;
    }

    pub(super) fn index_blocks(&mut self, turns: &[Turn], range: Range<usize>) {
        for index in range {
            let first = self.row_start(index);
            match &turns[index] {
                Turn::User(user) => {
                    self.block_rows.insert(user.block.id.clone(), first);
                }
                Turn::Agent(agent) => {
                    for block in &agent.blocks {
                        self.block_rows.insert(block.id().to_owned(), first);
                    }
                    let drawn = self.drawn_of(agent);
                    let shown = self.feed_items(agent);
                    let tail = first + shown.len();
                    for (at, item) in drawn.items.iter().enumerate() {
                        let row = shown
                            .iter()
                            .position(|shown| *shown == at)
                            .map_or(tail, |offset| first + offset);
                        for id in item_block_ids(item) {
                            self.block_rows.insert(id.to_owned(), row);
                        }
                    }
                }
            }
        }
    }

    fn tail_turn(&self) -> usize {
        let turns = self.turns();
        turns
            .iter()
            .rposition(|turn| matches!(turn, Turn::Agent(_)))
            .unwrap_or(turns.len().saturating_sub(1))
    }

    pub fn tail_row(&self) -> usize {
        self.row_start(self.tail_turn() + 1).saturating_sub(1)
    }

    pub fn turn_of_row(&self, row: usize) -> Option<usize> {
        self.row_parts.get(row).map(|row| row.turn)
    }

    pub fn anchor_floor(&self) -> Option<Pixels> {
        let turns = self.turns();
        let index = turns.len().checked_sub(1)?;
        let prompt = match &turns[index] {
            Turn::User(user) => &user.block,
            Turn::Agent(agent) => agent.user.as_ref()?,
        };
        if is_compaction_turn(prompt) {
            return None;
        }
        let start = turns
            .iter()
            .rposition(|turn| matches!(turn, Turn::User(user) if user.block.id == prompt.id))?;
        let rows = self.feed.rows();
        let (first, last) = (self.row_start(start), self.row_start(index));
        let kept: HashSet<&str> = rows[first..].iter().map(|row| row.key.as_str()).collect();
        let mut bounds = self.row_bounds.borrow_mut();
        bounds.retain(|key, _| kept.contains(key.as_str()));
        let height = |rows: &[Row<String>]| {
            rows.iter().try_fold(Pixels::ZERO, |sum, row| {
                bounds.get(&row.key).map(|row| sum + row.size.height)
            })
        };
        let above = height(&rows[first..last])?;
        let floor = (self.feed.state().viewport_bounds().size.height - above).max(Pixels::ZERO);
        let mut fit = self.tail_fit.borrow_mut();
        if fit.turn != turns[index].id() {
            *fit = TailFit {
                turn: turns[index].id().to_owned(),
                split: false,
            };
            self.tail_natural.set(None);
        }
        let splits = rows.len() - last > 1
            && if fit.split {
                height(&rows[last..]).is_none_or(|height| height >= floor - FIT_SLACK)
            } else {
                self.tail_natural
                    .get()
                    .is_some_and(|height| height >= floor)
            };
        if splits != fit.split {
            fit.split = splits;
            self.tail_natural.set(None);
            self.feed.state().remeasure_items(last..rows.len());
        }
        (!splits).then_some(floor)
    }

    pub fn render_row(&self, row: usize, paint: &Paint, tail: TurnTail) -> AnyElement {
        let Some(FeedRow { turn: index, part }) = self.row_parts.get(row).copied() else {
            return div().into_any_element();
        };
        let TurnTail {
            accessory,
            footer,
            approvals,
        } = tail;
        let approvals = (!approvals.is_empty()).then(|| {
            div()
                .debug_selector(|| "open-approvals".to_owned())
                .flex()
                .flex_col()
                .gap(px(APPROVALS_GAP))
                .px(px(APPROVALS_PAD_X))
                .pt(px(APPROVALS_PAD_TOP))
                .children(approvals)
        });
        let turns = self.turns();
        let last = index + 1 == turns.len();
        let final_row = row + 1 == self.row_parts.len();
        let whole = last && paint.anchor.is_some();
        let hidden = whole && matches!(part, Part::Item(_));
        let part = match part {
            Part::Tail if whole => Part::Whole,
            part => part,
        };
        let closes = !matches!(part, Part::Item(_));
        let floor = paint.anchor.filter(|_| final_row);
        let measured = self.feed.rows().get(row).map(|row| {
            let (rows, key) = (self.row_bounds.clone(), row.key.clone());
            move |bounds: Vec<Bounds<Pixels>>, _: &mut Window, _: &mut App| {
                if let Some(row) = bounds.first() {
                    rows.borrow_mut().insert(key.clone(), *row);
                }
            }
        });
        let natural = floor.map(|_| {
            let natural = self.tail_natural.clone();
            move |bounds: Vec<Bounds<Pixels>>, _: &mut Window, _: &mut App| {
                if let (Some(first), Some(last)) = (bounds.first(), bounds.last()) {
                    natural.set(Some(last.bottom() - first.top() + px(CONTENT_PAD_BOTTOM)));
                }
            }
        });
        let sending = (closes && self.sends_last(index)).then(|| {
            let id = turns[index].id();
            simple::sending_line(
                id,
                self.head_tracks(),
                paint.theme,
                self.line_agents(id, paint.theme, paint.actions),
            )
        });
        let content = match turns.get(index) {
            _ if hidden => div().into_any_element(),
            Some(Turn::User(turn)) if accessory.is_none() && sending.is_none() => {
                self.user_turn(turn, paint)
            }
            Some(Turn::User(turn)) => div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(self.user_turn(turn, paint))
                .children(accessory)
                .children(sending)
                .into_any_element(),
            Some(Turn::Agent(turn)) => self.agent_turn(
                turn,
                (last, index == self.tail_turn()),
                paint,
                accessory,
                part,
            ),
            None => div().into_any_element(),
        };
        let leaving = turns
            .get(index)
            .and_then(|turn| self.leaving_frame(turn.id(), paint.now));
        let content = match leaving.or_else(|| self.rising(index, paint)) {
            Some((lift, opacity)) => div()
                .relative()
                .top(lift)
                .opacity(opacity)
                .child(content)
                .into_any_element(),
            None => content,
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .when_some(measured, |row, measured| {
                row.on_children_prepainted(measured)
            })
            .child(
                div()
                    .w_full()
                    .max_w(px(CONTENT_MAX))
                    .min_w_0()
                    .text_step(TRANSCRIPT_TEXT)
                    .line_height(px(TRANSCRIPT_LINE))
                    .when_some(floor, |row, floor| row.min_h(floor))
                    .when_some(natural, |row, natural| row.on_children_prepainted(natural))
                    .when(closes, |row| row.pb(px(ROW_PAD_BOTTOM)))
                    .when(final_row, |row| row.pb(px(CONTENT_PAD_BOTTOM)))
                    .child(content)
                    .children(footer)
                    .children(approvals),
            )
            .into_any_element()
    }
}
