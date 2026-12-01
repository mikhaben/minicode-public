use std::collections::HashMap;
#[cfg(test)]
mod incremental_tests;
mod sent;
pub use sent::{held_place, is_compacting_session, session_sent_place};
use std::ops::Deref;
use std::sync::Arc;

use minicode_protocol::HarnessId;
use minicode_protocol::sessions::{
    AgentMessage, AgentMessageKind, Attachment, AutomationSender, Block, HostSession, LatestTurn,
    NoteCard, NoticeKind, PendingQuestion, SendingMessage, SendingMethod, Session, SessionStatus,
    SystemBlock, TaskStatus, TurnState, UsageLimit, UserBlock, Wake,
};
use minicode_protocol::settings::FollowUpBehavior;

use super::requests::{TurnRequest, running_turn_start, turn_request};
use super::work_status::{
    BackgroundTasks, BackgroundWork, WorkStatus, background_wait_status, background_work_of,
    work_items_of_blocks, work_status,
};
use minicode_kernel::js_trim;

#[derive(Clone, Debug, PartialEq)]
pub struct UserMessage(Arc<Block>);

impl UserMessage {
    pub fn new(block: Arc<Block>) -> Option<UserMessage> {
        matches!(block.as_ref(), Block::User(_)).then_some(UserMessage(block))
    }

    pub fn block(&self) -> &Arc<Block> {
        &self.0
    }
}

impl Deref for UserMessage {
    type Target = UserBlock;

    fn deref(&self) -> &UserBlock {
        match self.0.as_ref() {
            Block::User(user) => user,
            other => unreachable!(
                "UserMessage::new admits only user blocks, got {}",
                other.id()
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeKind {
    Report,
    Message,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentEnvelope {
    pub kind: EnvelopeKind,
    pub from: String,
    pub to: String,
    pub automation: Option<AutomationSender>,
    pub body: String,
}

pub fn is_report(kind: AgentMessageKind) -> bool {
    matches!(
        kind,
        AgentMessageKind::Outcome | AgentMessageKind::Attention | AgentMessageKind::Notice
    )
}

pub fn agent_envelope(messages: &[AgentMessage]) -> Option<AgentEnvelope> {
    if messages.is_empty() {
        return None;
    }
    let report = messages.iter().all(|message| is_report(message.kind));
    let shown: Vec<_> = messages
        .iter()
        .filter(|message| report || !is_report(message.kind))
        .collect();
    Some(AgentEnvelope {
        kind: if report {
            EnvelopeKind::Report
        } else {
            EnvelopeKind::Message
        },
        from: shown[0].from.clone(),
        to: shown[0].to.clone(),
        automation: shown[0].automation.clone(),
        body: shown
            .iter()
            .map(|message| message.body.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
    })
}

pub fn is_agent_steer(
    follow_up: Option<FollowUpBehavior>,
    messages: &[AgentMessage],
    running: bool,
) -> bool {
    running && follow_up == Some(FollowUpBehavior::Steer) && !messages.is_empty()
}

pub fn is_compact_command(text: &str) -> bool {
    js_trim(text).eq_ignore_ascii_case("/compact")
}

pub fn is_compaction_turn(block: &UserBlock) -> bool {
    !block.draft && block.compaction.is_some()
}

pub fn compaction_has_message(block: &UserBlock) -> bool {
    !is_compact_command(&block.text) || !block.attachments.is_empty() || block.note_card.is_some()
}

pub fn compaction_line(block: &UserBlock, live: bool) -> Option<&'static str> {
    match block.turn.as_ref().map(|turn| turn.state) {
        Some(TurnState::Submitted | TurnState::Running) => None,
        Some(TurnState::Settled) => Some("Conversation compacted"),
        Some(TurnState::Failed) => Some("Compaction failed"),
        Some(TurnState::Stopped | TurnState::Interrupted) => Some("Compaction stopped"),
        Some(TurnState::Idle | TurnState::Unknown) | None if live => None,
        Some(TurnState::Idle | TurnState::Unknown) | None => Some("Compaction not confirmed"),
    }
}

pub fn stopped_before_sending(turn: Option<&LatestTurn>) -> bool {
    turn.is_some_and(|turn| {
        turn.state == TurnState::Stopped
            && turn.dispatched_at.is_none()
            && turn.accepted_at.is_none()
    })
}

fn readable_text(block: &Block) -> Option<String> {
    let text = match block {
        Block::Assistant(assistant) => &assistant.text,
        Block::Tasks(tasks) => &tasks.text,
        _ => return None,
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = js_trim(&text);
    (!text.is_empty()).then(|| text.to_owned())
}

pub fn turn_copy_text(blocks: &[Arc<Block>]) -> String {
    blocks
        .iter()
        .filter_map(|block| readable_text(block))
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn turn_note_block_id(blocks: &[Arc<Block>]) -> Option<String> {
    blocks
        .iter()
        .rev()
        .find(|block| readable_text(block).is_some())
        .map(|block| block.id().to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReplyPart {
    Markdown {
        id: String,
        text: String,
        streaming: bool,
    },
    Tasks {
        id: String,
        block: Arc<Block>,
    },
    Image {
        id: String,
        block: Arc<Block>,
    },
    Visual {
        id: String,
        block: Arc<Block>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserTurnView {
    pub local: bool,
    pub id: String,
    pub block: UserMessage,
    pub copy_text: String,
    pub note_block_id: String,
    pub envelope: Option<AgentEnvelope>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnViewState {
    Running,
    Done,
    Stopped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnError {
    pub message: String,
    pub detail: Option<String>,
    pub at: Option<usize>,
    pub start_timed_out: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnNoticeKind {
    Interrupt,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnNotice {
    pub id: String,
    pub kind: TurnNoticeKind,
    pub text: String,
    pub at: usize,
    pub start_timed_out: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentTurnView {
    pub continuation: bool,
    pub continues: bool,
    pub work_blocks: Option<Vec<Arc<Block>>>,
    pub id: String,
    pub state: TurnViewState,
    pub harness: HarnessId,
    pub model: String,
    pub model_name: Option<String>,
    pub started_at: Option<i64>,
    pub duration_ms: Option<u64>,
    pub run_id: Option<String>,
    pub user: Option<UserMessage>,
    pub parts: Vec<ReplyPart>,
    pub streaming: bool,
    pub copy_text: String,
    pub note_block_id: Option<String>,
    pub request: Option<TurnRequest>,
    pub request_open: bool,
    pub background: Option<BackgroundWork>,
    pub wake: Option<Wake>,
    pub limit: Option<UsageLimit>,
    pub retry: Option<String>,
    pub error: Option<TurnError>,
    pub notices: Vec<TurnNotice>,
    pub auth_required: bool,
    pub compact: bool,
    pub blocks: Vec<Arc<Block>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    User(Arc<UserTurnView>),
    Agent(Arc<AgentTurnView>),
}

impl Turn {
    pub fn id(&self) -> &str {
        match self {
            Turn::User(turn) => &turn.id,
            Turn::Agent(turn) => &turn.id,
        }
    }

    fn same(&self, other: &Turn) -> bool {
        match (self, other) {
            (Turn::User(a), Turn::User(b)) => Arc::ptr_eq(a, b),
            (Turn::Agent(a), Turn::Agent(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

pub fn sent_turn(
    command_id: &str,
    text: &str,
    attachments: Vec<Attachment>,
    note_card: Option<NoteCard>,
) -> UserTurnView {
    let block = UserBlock {
        id: command_id.to_owned(),
        text: text.to_owned(),
        attachments,
        note_card,
        turn: Some(LatestTurn {
            run_id: String::new(),
            state: TurnState::Submitted,
            ..LatestTurn::default()
        }),
        ..UserBlock::default()
    };
    UserTurnView {
        local: true,
        id: format!("user:{command_id}"),
        block: UserMessage(Arc::new(Block::User(block))),
        copy_text: text.to_owned(),
        note_block_id: command_id.to_owned(),
        envelope: None,
    }
}

pub fn sent_at(user: &UserBlock) -> Option<i64> {
    user.started_at.or(user.accepted_at).or(user.dispatched_at)
}

pub fn sent_reply(sent: &UserTurnView, harness: HarnessId, model: &str) -> AgentTurnView {
    AgentTurnView {
        continuation: false,
        continues: false,
        work_blocks: None,
        id: format!("agent:{}", sent.block.id),
        state: TurnViewState::Running,
        harness,
        model: model.to_owned(),
        model_name: None,
        started_at: None,
        duration_ms: None,
        run_id: None,
        user: Some(sent.block.clone()),
        parts: Vec::new(),
        streaming: false,
        copy_text: String::new(),
        note_block_id: None,
        request: None,
        request_open: false,
        background: None,
        wake: None,
        limit: None,
        retry: None,
        error: None,
        notices: Vec::new(),
        auth_required: false,
        compact: false,
        blocks: Vec::new(),
    }
}

struct Reply {
    parts: Vec<ReplyPart>,
    notices: Vec<TurnNotice>,
    failure_at: Option<usize>,
}

fn notice_kind(system: &SystemBlock) -> Option<TurnNoticeKind> {
    match system.notice {
        Some(NoticeKind::Interrupt) => Some(TurnNoticeKind::Interrupt),
        Some(NoticeKind::Error) => Some(TurnNoticeKind::Error),
        _ => None,
    }
}

fn failure_of(blocks: &[Arc<Block>], state: TurnViewState) -> Option<&SystemBlock> {
    blocks
        .iter()
        .rev()
        .find_map(|block| error_notice(block))
        .filter(|_| state == TurnViewState::Failed)
}

fn reply_of(blocks: &[Arc<Block>], running: bool, failure: Option<&SystemBlock>) -> Reply {
    struct Run {
        id: String,
        texts: Vec<String>,
        streaming: bool,
    }
    let mut parts = Vec::new();
    let mut notices = Vec::new();
    let mut failure_at = None;
    let mut run: Option<Run> = None;
    let flush = |run: &mut Option<Run>, parts: &mut Vec<ReplyPart>| {
        if let Some(run) = run.take() {
            parts.push(ReplyPart::Markdown {
                id: run.id,
                text: run.texts.join("\n\n"),
                streaming: run.streaming && running,
            });
        }
    };
    for block in blocks {
        match block.as_ref() {
            Block::Assistant(assistant) if !js_trim(&assistant.text).is_empty() => {
                let current = run.get_or_insert_with(|| Run {
                    id: assistant.id.clone(),
                    texts: Vec::new(),
                    streaming: false,
                });
                current.texts.push(assistant.text.clone());
                current.streaming = assistant.streaming;
            }
            Block::Tasks(tasks)
                if tasks
                    .items
                    .iter()
                    .any(|item| item.status != TaskStatus::Unknown) =>
            {
                flush(&mut run, &mut parts);
                parts.push(ReplyPart::Tasks {
                    id: tasks.id.clone(),
                    block: block.clone(),
                });
            }
            Block::Image(image) => {
                flush(&mut run, &mut parts);
                parts.push(ReplyPart::Image {
                    id: image.id.clone(),
                    block: block.clone(),
                });
            }
            Block::Visual(visual) => {
                flush(&mut run, &mut parts);
                parts.push(ReplyPart::Visual {
                    id: visual.id.clone(),
                    block: block.clone(),
                });
            }
            Block::System(system) => {
                let Some(kind) = notice_kind(system) else {
                    continue;
                };
                flush(&mut run, &mut parts);
                if failure.is_some_and(|failure| std::ptr::eq(failure, system)) {
                    failure_at = Some(parts.len());
                } else {
                    notices.push(TurnNotice {
                        id: system.id.clone(),
                        kind,
                        text: system.text.clone(),
                        at: parts.len(),
                        start_timed_out: system.start_timed_out,
                    });
                }
            }
            _ => {}
        }
    }
    flush(&mut run, &mut parts);
    Reply {
        parts,
        notices,
        failure_at,
    }
}

fn agent_state(user: Option<&UserBlock>, session: &Session, last: bool) -> TurnViewState {
    match user
        .and_then(|user| user.turn.as_ref())
        .map(|turn| turn.state)
    {
        Some(TurnState::Submitted | TurnState::Running) => TurnViewState::Running,
        Some(TurnState::Settled) => TurnViewState::Done,
        Some(TurnState::Failed) => TurnViewState::Failed,
        Some(TurnState::Stopped | TurnState::Interrupted) => TurnViewState::Stopped,
        _ if last && session.busy => TurnViewState::Running,
        _ => TurnViewState::Done,
    }
}

pub fn session_background(session: &Session) -> Option<BackgroundWork> {
    background_work_of(
        BackgroundTasks::Titles(session.background_tasks.clone()),
        (session.background_agents > 0).then_some(session.background_agents),
    )
}

fn error_notice(block: &Block) -> Option<&SystemBlock> {
    match block {
        Block::System(system) if system.notice == Some(NoticeKind::Error) => Some(system),
        _ => None,
    }
}

fn agent_turn(
    user: Option<&UserMessage>,
    blocks: &[Arc<Block>],
    session: &Session,
    last: bool,
    compact: bool,
    running: bool,
) -> Option<AgentTurnView> {
    let user_block = user.map(Deref::deref);
    let state = agent_state(user_block, session, last);
    let pending = last.then_some(session.pending_question.as_ref()).flatten();
    let limit = last.then(|| session.usage_limit.clone()).flatten();
    let background = last.then(|| session_background(session)).flatten();
    let wake = user_block.and_then(|user| user.wake.clone());
    if !compact
        && wake.is_none()
        && blocks.is_empty()
        && state == TurnViewState::Done
        && pending.is_none()
        && limit.is_none()
    {
        return None;
    }
    let first_id = user_block.map_or_else(|| blocks[0].id(), |user| user.id.as_str());
    let run_id = user_block
        .and_then(|user| user.turn.as_ref())
        .map(|turn| turn.run_id.as_str());
    let request = turn_request(blocks, run_id, &session.cwd, pending);
    let request_open = last && running && request.as_ref().is_some_and(TurnRequest::is_waiting);
    let failure = failure_of(blocks, state);
    let Reply {
        parts,
        notices,
        failure_at,
    } = reply_of(blocks, state == TurnViewState::Running, failure);
    let streaming = matches!(
        parts.last(),
        Some(ReplyPart::Markdown {
            streaming: true,
            ..
        })
    );
    let error = (state == TurnViewState::Failed).then(|| TurnError {
        message: user_block
            .and_then(|user| user.turn.as_ref())
            .and_then(|turn| turn.error.clone())
            .filter(|message| !message.is_empty())
            .unwrap_or_else(|| "The turn failed".to_owned()),
        detail: failure.map(|failure| failure.text.clone()),
        at: failure_at,
        start_timed_out: failure.is_some_and(|failure| failure.start_timed_out),
    });
    let retry = (last && state == TurnViewState::Running)
        .then(|| session.provider_retry.as_deref().map(js_trim))
        .flatten()
        .filter(|retry| !retry.is_empty())
        .map(str::to_owned);
    let auth_required = blocks
        .iter()
        .any(|block| matches!(block.as_ref(), Block::System(system) if system.auth_required));
    let started_at = user_block.and_then(sent_at);
    let turn_model = user_block.and_then(|user| user.turn_model.as_ref());
    Some(AgentTurnView {
        continuation: false,
        continues: false,
        work_blocks: None,
        id: format!("agent:{first_id}"),
        state,
        harness: turn_model.map_or(session.harness, |model| model.harness),
        model: turn_model.map_or_else(|| session.model.clone(), |model| model.id.clone()),
        model_name: turn_model.map(|model| model.name.clone()),
        started_at,
        duration_ms: user_block.and_then(|user| user.duration_ms),
        run_id: run_id.filter(|run| !run.is_empty()).map(str::to_owned),
        user: user.cloned(),
        parts,
        streaming,
        copy_text: turn_copy_text(blocks),
        note_block_id: turn_note_block_id(blocks),
        request,
        request_open,
        background,
        wake,
        limit,
        retry,
        error,
        notices,
        auth_required,
        compact,
        blocks: blocks.to_vec(),
    })
}

pub fn open_turn_request(turns: &[Turn]) -> Option<&TurnRequest> {
    turns
        .iter()
        .rev()
        .find_map(|turn| match turn {
            Turn::Agent(turn) => Some(turn),
            Turn::User(_) => None,
        })
        .filter(|turn| turn.request_open)
        .and_then(|turn| turn.request.as_ref())
}

pub fn turn_status(turn: &AgentTurnView) -> WorkStatus {
    if turn.state == TurnViewState::Running && turn.compact {
        return WorkStatus {
            key: "compacting".to_owned(),
            label: "Compacting context…".to_owned(),
            live: true,
            wave: true,
        };
    }
    let not_sent = turn.state == TurnViewState::Stopped
        && stopped_before_sending(turn.user.as_ref().and_then(|user| user.turn.as_ref()));
    if not_sent {
        return WorkStatus {
            key: "not-sent".to_owned(),
            label: "Stopped before sending".to_owned(),
            live: false,
            wave: false,
        };
    }
    if turn.state != TurnViewState::Running
        && let Some(background) = &turn.background
    {
        return background_wait_status(background);
    }
    let blocks = turn.work_blocks.as_ref().unwrap_or(&turn.blocks);
    work_status(
        &work_items_of_blocks(blocks),
        turn.state == TurnViewState::Running,
        matches!(turn.request, Some(TurnRequest::Question { .. })),
        turn.background.as_ref(),
    )
}

#[derive(Clone, Debug, PartialEq)]
struct LastContext {
    busy: bool,
    pending_question: Option<PendingQuestion>,
    usage_limit: Option<UsageLimit>,
    background_tasks: Vec<String>,
    background_agents: u32,
    provider_retry: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct SegmentContext {
    harness: HarnessId,
    model: String,
    cwd: String,
    last: Option<LastContext>,
    from: usize,
    to: usize,
    continuation: bool,
    continues: bool,
}

#[derive(Clone, Debug)]
struct SegmentInputs {
    user: Option<Arc<Block>>,
    blocks: Vec<Arc<Block>>,
    context: SegmentContext,
}

#[derive(Clone, Debug, Default)]
pub struct Turns {
    list: Arc<Vec<Turn>>,
    source: Vec<Arc<Block>>,
    context: Option<GroupingContext>,
    prepared: Vec<Arc<PreparedGroup>>,
}

#[derive(Clone, Debug, PartialEq)]
struct GroupingContext {
    harness: HarnessId,
    model: String,
    cwd: String,
}

#[derive(Clone, Debug)]
struct PreparedGroup {
    from: usize,
    turns: Vec<Turn>,
    inputs: HashMap<String, SegmentInputs>,
}

impl Turns {
    pub fn list(&self) -> &Arc<Vec<Turn>> {
        &self.list
    }

    pub fn changes_since(&self, previous: Option<&Turns>) -> TurnChanges {
        let old = previous.map_or(&[][..], |turns| turns.list.as_slice());
        let prefix = old
            .iter()
            .zip(self.list.iter())
            .take_while(|(a, b)| a.same(b))
            .count();
        let room = old.len().min(self.list.len()) - prefix;
        let suffix = old
            .iter()
            .rev()
            .zip(self.list.iter().rev())
            .take(room)
            .take_while(|(a, b)| a.same(b))
            .count();
        TurnChanges {
            old: prefix..old.len() - suffix,
            new: prefix..self.list.len() - suffix,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnChanges {
    pub old: std::ops::Range<usize>,
    pub new: std::ops::Range<usize>,
}

fn same_blocks(a: &[Arc<Block>], b: &[Arc<Block>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
}

fn same_user(a: Option<&Arc<Block>>, b: Option<&Arc<Block>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

struct Steer {
    block: UserMessage,
    at: usize,
}

#[derive(Default)]
struct Group {
    from: usize,
    user: Option<UserMessage>,
    steers: Vec<Steer>,
    blocks: Vec<Arc<Block>>,
}

impl Group {
    fn is_empty(&self) -> bool {
        self.user.is_none() && self.blocks.is_empty()
    }
}

fn is_steer(block: &UserBlock, group: &Group) -> bool {
    block.turn.is_none()
        && !block.draft
        && group.user.as_ref().is_some_and(|user| user.turn.is_some())
}

fn user_turn(block: &UserMessage, previous: &HashMap<&str, &Turn>) -> Arc<UserTurnView> {
    let id = format!("user:{}", block.id);
    if let Some(Turn::User(old)) = previous.get(id.as_str())
        && Arc::ptr_eq(old.block.block(), block.block())
    {
        return old.clone();
    }
    let envelope = agent_envelope(&block.agent_messages);
    Arc::new(UserTurnView {
        local: false,
        copy_text: envelope
            .as_ref()
            .map_or_else(|| block.text.clone(), |envelope| envelope.body.clone()),
        note_block_id: block.id.clone(),
        id,
        block: block.clone(),
        envelope,
    })
}

pub fn group_turns(blocks: &[Arc<Block>], session: &Session, previous: Option<&Turns>) -> Turns {
    let context = GroupingContext {
        harness: session.harness,
        model: session.model.clone(),
        cwd: session.cwd.clone(),
    };
    let prefix = previous
        .filter(|previous| previous.context.as_ref() == Some(&context))
        .map_or(0, |previous| {
            let changed = previous
                .source
                .iter()
                .zip(blocks)
                .position(|(old, new)| !Arc::ptr_eq(old, new))
                .unwrap_or(previous.source.len().min(blocks.len()));
            let mut prefix = previous
                .prepared
                .partition_point(|group| group.from <= changed)
                .saturating_sub(1);
            if prefix > 0 && previous.prepared[prefix].from == changed {
                prefix -= 1;
            }
            prefix
        });
    let source_start = previous
        .and_then(|previous| previous.prepared.get(prefix))
        .filter(|_| prefix > 0)
        .map_or(0, |group| group.from);
    let mut groups: Vec<Group> = Vec::new();
    let mut current = Group {
        from: source_start,
        ..Group::default()
    };
    for (index, block) in blocks.iter().enumerate().skip(source_start) {
        let Some(user) = UserMessage::new(block.clone()) else {
            current.blocks.push(block.clone());
            continue;
        };
        if is_steer(&user, &current) {
            let at = current.blocks.len();
            current.steers.push(Steer { block: user, at });
            continue;
        }
        if !current.is_empty() {
            groups.push(std::mem::take(&mut current));
        }
        current.from = index;
        current.user = Some(user);
    }
    if !current.is_empty() {
        groups.push(current);
    }
    let known: HashMap<&str, &Turn> = previous
        .map(|previous| {
            previous.prepared[prefix..]
                .iter()
                .flat_map(|group| &group.turns)
                .map(|turn| (turn.id(), turn))
                .collect()
        })
        .unwrap_or_default();
    let known_inputs: HashMap<&str, &SegmentInputs> = previous
        .map(|previous| {
            previous.prepared[prefix..]
                .iter()
                .flat_map(|group| &group.inputs)
                .map(|(id, inputs)| (id.as_str(), inputs))
                .collect()
        })
        .unwrap_or_default();
    let running = running_turn_start(blocks, session.busy).is_some();
    let mut prepared =
        previous.map_or_else(Vec::new, |previous| previous.prepared[..prefix].to_vec());
    let mut turns: Vec<Turn> = prepared
        .iter()
        .flat_map(|group| &group.turns)
        .cloned()
        .collect();
    let count = groups.len();
    for (index, group) in groups.iter().enumerate() {
        #[cfg(test)]
        incremental_tests::prepared();
        let output_start = turns.len();
        let mut inputs = HashMap::new();
        let last = index + 1 == count;
        let compact = group
            .user
            .as_ref()
            .is_some_and(|user| is_compaction_turn(user));
        if let Some(user) = &group.user
            && !(compact && !compaction_has_message(user))
            && user.wake.is_none()
        {
            turns.push(Turn::User(user_turn(user, &known)));
        }
        let last_context = last.then(|| LastContext {
            busy: session.busy,
            pending_question: session.pending_question.clone(),
            usage_limit: session.usage_limit.clone(),
            background_tasks: session.background_tasks.clone(),
            background_agents: session.background_agents,
            provider_retry: session.provider_retry.clone(),
        });
        let mut full: Option<Option<AgentTurnView>> = None;
        for segment in 0..=group.steers.len() {
            let before = segment.checked_sub(1).map(|at| &group.steers[at]);
            let after = group.steers.get(segment);
            if let Some(before) = before {
                turns.push(Turn::User(user_turn(&before.block, &known)));
            }
            let first_id = before
                .map(|steer| steer.block.id.as_str())
                .or(group.user.as_ref().map(|user| user.id.as_str()))
                .unwrap_or_else(|| group.blocks[0].id());
            let id = format!("agent:{first_id}");
            let context = SegmentContext {
                harness: session.harness,
                model: session.model.clone(),
                cwd: session.cwd.clone(),
                last: last_context.clone(),
                from: before.map_or(0, |steer| steer.at),
                to: after.map_or(group.blocks.len(), |steer| steer.at),
                continuation: before.is_some(),
                continues: after.is_some(),
            };
            let segment_inputs = SegmentInputs {
                user: group.user.as_ref().map(|user| user.block().clone()),
                blocks: group.blocks.clone(),
                context,
            };
            if let (Some(old @ Turn::Agent(_)), Some(was)) =
                (known.get(id.as_str()), known_inputs.get(id.as_str()))
                && same_user(was.user.as_ref(), segment_inputs.user.as_ref())
                && was.context == segment_inputs.context
                && same_blocks(&was.blocks, &group.blocks)
            {
                turns.push((*old).clone());
                inputs.insert(id, segment_inputs);
                continue;
            }
            let turn = full.get_or_insert_with(|| {
                agent_turn(
                    group.user.as_ref(),
                    &group.blocks,
                    session,
                    last,
                    compact,
                    last && running,
                )
            });
            let Some(turn) = turn else {
                continue;
            };
            let next = if group.steers.is_empty() {
                turn.clone()
            } else {
                let from = segment_inputs.context.from;
                let to = segment_inputs.context.to;
                let blocks = group.blocks[from..to].to_vec();
                let reply = reply_of(
                    &blocks,
                    turn.state == TurnViewState::Running && after.is_none(),
                    failure_of(&group.blocks, turn.state),
                );
                AgentTurnView {
                    id: id.clone(),
                    parts: reply.parts,
                    notices: reply.notices,
                    error: turn.error.clone().map(|error| TurnError {
                        at: reply.failure_at,
                        ..error
                    }),
                    blocks,
                    work_blocks: Some(group.blocks.clone()),
                    streaming: after.is_none() && turn.streaming,
                    continuation: before.is_some(),
                    continues: after.is_some(),
                    ..turn.clone()
                }
            };
            inputs.insert(id, segment_inputs);
            turns.push(Turn::Agent(Arc::new(next)));
        }
        prepared.push(Arc::new(PreparedGroup {
            from: group.from,
            turns: turns[output_start..].to_vec(),
            inputs,
        }));
    }
    if let Some(previous) = previous
        && previous.list.len() == turns.len()
        && previous.list.iter().zip(&turns).all(|(a, b)| a.same(b))
    {
        return Turns {
            list: previous.list.clone(),
            source: blocks.to_vec(),
            context: Some(context),
            prepared,
        };
    }
    Turns {
        list: Arc::new(turns),
        source: blocks.to_vec(),
        context: Some(context),
        prepared,
    }
}

pub fn held_messages(session: &Session) -> Vec<&SendingMessage> {
    session
        .sending
        .iter()
        .filter(|message| {
            message.refused.is_none()
                && !session.blocks.iter().any(|block| block.id() == message.id)
                && !session
                    .queued_messages
                    .iter()
                    .any(|queued| queued.id == message.id)
        })
        .collect()
}
