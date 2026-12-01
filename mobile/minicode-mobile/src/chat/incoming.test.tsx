import 'expo';
import '../app/runtime';
import { act, fireEvent, screen, within } from '@testing-library/react-native';
import * as Clipboard from 'expo-clipboard';
import type { AgentMessage, HostSession, PendingQuestion } from '@minicode/protocol';
import { loadPrefsSync } from '../data/prefs';
import { disposeMachineData } from '../data/sourceData';
import { launchChat } from '../testing/chatWorld';
import { presentSheets, settle } from '../testing/home';

beforeEach(() => { jest.useFakeTimers(); loadPrefsSync(); });
afterEach(() => { disposeMachineData(); jest.runOnlyPendingTimers(); jest.useRealTimers(); });

const CWD = '/Users/demo/code/minicode';
/** A report from `session-rich`, which the demo machine lists as "Polish the session sidebar". */
const report: AgentMessage = { version: 1, kind: 'outcome', status: 'settled', from: 'session-rich', to: 'parent', body: 'Research is **ready**.' };
const raw = `<minicode kind="outcome" from="session-rich">\n${report.body}\n</minicode>`;
/**
 * A running parent whose queue holds the user's own messages around an incoming report; once
 * `delivered`, the report has started its turn and the parent replied.
 */
function parent(delivered = false, change: (value: HostSession) => HostSession = value => value): HostSession {
  return change({
    app: 'minicode', projectId: 'project-minicode', revision: delivered ? 2 : 1, createdAt: 0, updatedAt: 0, status: delivered ? 'idle' : 'running', ...(delivered ? {} : { runId: 'first' }),
    session: {
      id: 'parent', cwd: CWD, harness: 'claude', model: 'claude:opus-5-5', modelSettings: {}, runtimeMode: 'supervised', title: 'Parent', busy: !delivered,
      blocks: [
        { id: 'ask', role: 'user', text: 'Start research', startedAt: 1000, turn: { runId: 'first', state: delivered ? 'settled' : 'running' } },
        { id: 'reply', role: 'assistant', text: 'Started the worker.' },
        ...delivered ? [
          { id: 'report', role: 'user' as const, text: raw, agentMessages: [report], startedAt: 2000, turn: { runId: 'report-run', state: 'settled' as const } },
          { id: 'response', role: 'assistant' as const, text: 'I will combine the findings.' },
        ] : [],
      ],
      queuedMessages: [
        // The user's own message whose text merely looks like an envelope stays the user's.
        { id: 'own-first', text: raw, attachments: [] },
        ...delivered ? [] : [{ id: 'incoming', text: raw, agentMessages: [report], attachments: [] }],
        { id: 'own-last', text: 'My follow-up', attachments: [] },
      ],
    },
  });
}
/** A session `parent` started, whose queue holds a follow-up from it and a report from another agent. */
function child(): HostSession {
  return {
    app: 'minicode', projectId: 'project-minicode', revision: 1, createdAt: 0, updatedAt: 0, status: 'running', runId: 'child-run',
    session: {
      id: 'child', cwd: CWD, harness: 'claude', model: 'claude:opus-5-5', modelSettings: {}, runtimeMode: 'supervised', title: 'Worker', busy: true, parentSessionId: 'session-rich',
      blocks: [{ id: 'task', role: 'user', text: 'Research', startedAt: 1000, turn: { runId: 'child-run', state: 'running' } }],
      queuedMessages: [{ id: 'follow', text: 'raw', agentMessages: [{ version: 1, kind: 'message', from: 'session-rich', to: 'child', body: 'Also check the docs.' }], attachments: [] }],
    },
  };
}
const transcript = () => within(screen.getByTestId('transcript'));
const composer = () => within(screen.getByTestId('composer-band'));

// D237 queued reports, desktop D6. Defects: an incoming report shows among the user's own queued
// lines over the composer, without its sender; offers the user Steer, Remove or Edit over it;
// loses its body; a text or role heuristic takes the user's envelope-like message for an agent's;
// or the delivered report vanishes, gains a bubble, or merges its reply into the earlier turn.
test('an incoming report is a read-only row that expands to its markdown, before and after delivery', async () => {
  let delivered = false;
  const world = await launchChat({ parent: () => parent(delivered) });
  await world.openChat('parent');
  const row = transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done, queued' });
  expect(row.props.accessibilityState).toMatchObject({ expanded: false });
  expect(transcript().getByText('Polish the session sidebar')).toBeOnTheScreen();
  expect(transcript().queryByText(/Research is/)).not.toBeOnTheScreen();
  expect(transcript().queryByText(/Queued · \d of \d/)).not.toBeOnTheScreen();
  expect(transcript().queryByRole('button', { name: /^Steer/ })).not.toBeOnTheScreen();
  expect(transcript().queryByRole('button', { name: /, actions$/ })).not.toBeOnTheScreen();
  expect(composer().queryByText(report.body)).not.toBeOnTheScreen();
  // The user's own lines keep the composer queue and their Steer, the envelope-like one by its text.
  expect(composer().getByText(raw)).toBeOnTheScreen();
  expect(composer().getByText('My follow-up')).toBeOnTheScreen();
  expect(composer().getByRole('button', { name: 'Steer: My follow-up' })).toBeOnTheScreen();

  await fireEvent.press(row);
  await settle(world.scheduler);
  expect(transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done, queued' }).props.accessibilityState).toMatchObject({ expanded: true });
  expect(transcript().getByText('ready')).toBeOnTheScreen();
  expect(transcript().queryByText(/\*\*/)).not.toBeOnTheScreen();
  await fireEvent.press(transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done, queued' }));
  await presentSheets(); await settle(world.scheduler);
  expect(transcript().queryByText(/Research is/)).not.toBeOnTheScreen();
  expect(screen.queryByRole('button', { name: 'Remove' })).not.toBeOnTheScreen();
  expect(world.called('sessions.queue.steer')).toEqual([]);
  expect(world.called('sessions.queue.remove')).toEqual([]);

  delivered = true;
  await act(async () => { world.resnapshot(parent(true), '2'); });
  await settle(world.scheduler, 2000);
  expect(transcript().queryByText('Queued')).not.toBeOnTheScreen();
  const turn = within(screen.getByTestId('turn:user:report'));
  const shown = turn.getByRole('button', { name: 'Report from Polish the session sidebar, Done' });
  expect(shown.props.accessibilityState).toMatchObject({ expanded: false });
  expect(transcript().queryByText(/Research is/)).not.toBeOnTheScreen();
  expect(transcript().queryByText(/<minicode/)).not.toBeOnTheScreen();
  // The reply keeps its own turn, after the report's row.
  expect(within(screen.getByTestId('turn:agent:report')).getByText('I will combine the findings.')).toBeOnTheScreen();
  const ids = screen.getAllByTestId(/^turn:/).map(item => item.props.testID);
  expect(ids.slice(ids.indexOf('turn:user:report'))).toEqual(['turn:user:report', 'turn:agent:report']);
  await fireEvent.press(shown);
  expect(turn.getByText('ready')).toBeOnTheScreen();
  expect(composer().getByText('My follow-up')).toBeOnTheScreen();
});

test('a report reads under its sender\'s shown title, without the harness the daemon stores before it', async () => {
  const world = await launchChat({ parent: () => parent(true) });
  const rich = (await world.source.call('sessions.list', { projectId: 'project-minicode' })).find(row => row.id === 'session-rich')!;
  await act(async () => { await world.source.call('sessions.update', { projectId: rich.projectId, sessionId: 'session-rich', title: 'claude · Polish the session sidebar' }); });
  await world.openChat('parent');
  await settle(world.scheduler, 2000);
  expect(transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done' })).toBeOnTheScreen();
  expect(transcript().queryByText(/claude · /)).not.toBeOnTheScreen();
});

// Desktop D6 on a paused queue. Defects: a queue holding only incoming reports hides its pause and
// Resume, or a queue with both kinds says it is paused twice.
test("an agent-only paused queue resumes from the transcript; with the user's messages too it says so once", async () => {
  // The user interrupted the turn, which pauses what waits behind it.
  const paused = (id: string, own: boolean) => (value: HostSession): HostSession => ({ ...value, status: 'idle', session: { ...value.session, id, busy: false, queueStatus: 'paused',
    blocks: [{ id: 'ask', role: 'user', text: 'Start research', startedAt: 1000, turn: { runId: 'first', state: 'stopped' } }],
    queuedMessages: value.session.queuedMessages!.filter(item => own || item.agentMessages?.length) } });
  const world = await launchChat({ alone: () => parent(false, paused('alone', false)), both: () => parent(false, paused('both', true)),
    child: () => { const value = parent(false, paused('child', false)); return { ...value, session: { ...value.session, parentSessionId: 'session-rich' } }; } });
  await world.openChat('alone');
  expect(transcript().getByText('Queue paused')).toBeOnTheScreen();
  expect(transcript().getByText('Queued')).toBeOnTheScreen();
  await fireEvent.press(transcript().getByRole('button', { name: 'Resume the queue' }));
  await settle(world.scheduler);
  expect(world.called('sessions.queue.resume').map(call => call.params)).toEqual([{ sessionId: 'alone' }]);
  await world.openChat('both');
  expect(screen.getAllByText('Queue paused')).toHaveLength(1);
  expect(composer().getByText('Queue paused')).toBeOnTheScreen();
  await world.openChat('child');
  await fireEvent.press(transcript().getByRole('button', { name: 'Resume the queue' }));
  await settle(world.scheduler);
  expect(world.called('sessions.queue.resume').map(call => call.params)).toEqual([{ sessionId: 'alone' }, { sessionId: 'child' }]);
});

// A child's composer does not take ownership of another session's queued message.
test("a child's chat shows its parent's queued message from its sender, without controls", async () => {
  const world = await launchChat({ child });
  await world.openChat('child');
  expect(transcript().getByRole('button', { name: 'Message from Polish the session sidebar' })).toBeOnTheScreen();
  expect(transcript().getByText('Also check the docs.')).toBeOnTheScreen();
  expect(transcript().getByText('Queued')).toBeOnTheScreen();
  expect(transcript().queryByRole('button', { name: 'Discard' })).not.toBeOnTheScreen();
  expect(screen.queryByRole('button', { name: /^Steer/ })).not.toBeOnTheScreen();
  expect(screen.queryByRole('button', { name: /, actions$/ })).not.toBeOnTheScreen();
  expect(screen.getByLabelText('Message')).toBeOnTheScreen();
});

// Plan task 3.1. Defects: a run reads under the session it fired into or as the user's message, or its waiting message offers controls.
test("an automation's delivered and queued runs read under its stamped name, without controls", async () => {
  const automation = { id: 'daily', name: 'Morning brief' };
  const message = { version: 1, kind: 'message' as const, from: 'child', to: 'child', origin: { kind: 'automation' as const, automationId: 'daily' }, automation };
  const routine = (): HostSession => {
    const value = child();
    value.session.blocks = [{ id: 'run', role: 'user', actor: message.origin, text: '<minicode kind="automation">raw</minicode>', agentMessages: [{ ...message, body: 'Summarize my day' }], startedAt: 1000, turn: { runId: 'child-run', state: 'running' } }];
    value.session.queuedMessages = [{ id: 'next', text: 'raw', followUp: 'queue', agentMessages: [{ ...message, body: 'Check the build' }], attachments: [] }];
    return value;
  };
  const world = await launchChat({ child: routine });
  await world.openChat('child');
  expect(transcript().getAllByLabelText('Message from Morning brief')).toHaveLength(2);
  expect(transcript().getByText('Summarize my day')).toBeOnTheScreen();
  expect(transcript().getByText('Check the build')).toBeOnTheScreen();
  expect(transcript().queryByText(/minicode kind/)).not.toBeOnTheScreen();
  expect(transcript().queryByLabelText('Message from Worker')).not.toBeOnTheScreen();
  expect(transcript().queryByRole('button', { name: 'Discard' })).not.toBeOnTheScreen();
  expect(screen.queryByRole('button', { name: /^Steer/ })).not.toBeOnTheScreen();
});

// Owner ruling 2026-10-23: agent messages always steer. Defects: the parent's message or a report
// on its way into the child's running turn shows tagged Queued, as if it waited for the turn to end.
test("another session's steer into the running turn shows as steered, not queued", async () => {
  const report: AgentMessage = { version: 1, kind: 'outcome', status: 'settled', from: 'session-rich', to: 'child', body: 'Done.' };
  const steering = (): HostSession => {
    const value = child();
    return { ...value, session: { ...value.session, queueStatus: 'paused', queuedMessages: [
      { ...value.session.queuedMessages![0]!, followUp: 'steer' },
      { id: 'report', text: 'raw', agentMessages: [report], followUp: 'steer', attachments: [] },
    ] } };
  };
  const world = await launchChat({ child: steering });
  await world.openChat('child');
  expect(transcript().getByRole('button', { name: 'Message from Polish the session sidebar' })).toBeOnTheScreen();
  expect(transcript().getByText('Also check the docs.')).toBeOnTheScreen();
  expect(transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done' })).toBeOnTheScreen();
  expect(transcript().queryByText('Queued')).not.toBeOnTheScreen();
  expect(transcript().queryByText('Queue paused')).not.toBeOnTheScreen();
  // Left over once the turn ended, they wait for the paused queue like any other.
  const value = steering();
  await act(async () => world.resnapshot({ ...value, revision: 2, status: 'idle', runId: null, session: { ...value.session, busy: false } }, '2', 'child'));
  await settle(world.scheduler);
  expect(transcript().getByText('Queue paused')).toBeOnTheScreen();
  expect(transcript().getAllByText('Queued')).toHaveLength(2);
  expect(transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done, queued' })).toBeOnTheScreen();
});

// Backend D282, D214, D298. Defects: another session's message whose delivery is uncertain offers
// the user no way out, so the paused queue stays paused for good, or the pause over it offers a
// Resume the machine refuses; one still waiting in the paused queue has no Discard.
test("another session's message whose delivery is uncertain or that waits in a paused queue offers Discard, and no Resume past an uncertain one", async () => {
  const uncertain = (): HostSession => {
    const value = child();
    return { ...value, status: 'idle', runId: null, session: { ...value.session, busy: false, parentSessionId: undefined, queueStatus: 'paused', uncertainQueueIds: ['follow'], queuedMessages: [
      { ...value.session.queuedMessages![0]!, followUp: 'steer' },
      { id: 'task', text: 'raw', agentMessages: [{ version: 1, kind: 'task', from: 'session-rich', to: 'child', body: 'Then the tests.' }], followUp: 'queue', attachments: [] },
    ] } };
  };
  const world = await launchChat({ child: uncertain });
  await world.openChat('child');
  expect(transcript().getByText('Queue paused: discard the uncertain message to resume')).toBeOnTheScreen();
  expect(transcript().queryByRole('button', { name: 'Resume the queue' })).not.toBeOnTheScreen();
  expect(transcript().getAllByText('Delivery uncertain')).toHaveLength(1);
  const discards = transcript().getAllByRole('button', { name: 'Discard' });
  expect(discards).toHaveLength(2);
  await act(async () => { fireEvent.press(discards[0]!); });
  await act(async () => { fireEvent.press(discards[1]!); });
  await settle(world.scheduler);
  expect(world.called('sessions.queue.remove').map(call => call.params)).toEqual([{ sessionId: 'child', queueId: 'follow' }, { sessionId: 'child', queueId: 'task' }]);
});

/** Where `element` comes in the transcript's reading order. */
function place(element: ReturnType<typeof screen.getByTestId>): number {
  let at = 0, found = -1;
  const walk = (node: ReturnType<typeof screen.getByTestId>) => {
    if (node === element) found = at;
    at++;
    for (const child of node.children) if (typeof child !== 'string') walk(child);
  };
  walk(screen.getByTestId('transcript'));
  return found;
}
const QUESTION: PendingQuestion = { requestId: 'undo', title: 'Undo safety', questions: [{ id: 'mode', header: 'Undo safety', prompt: 'In place or isolated worktrees?', allowCustom: true, multiSelect: false,
  options: [{ id: 'place', label: 'In place' }, { id: 'trees', label: 'Isolated worktrees' }] }] };
const waitsOn = (request: 'question' | 'approval') => (value: HostSession): HostSession => ({ ...value, session: { ...value.session,
  ...request === 'question' ? { pendingQuestion: QUESTION } : {},
  blocks: [...value.session.blocks!, ...request === 'question' ? [] : [{ id: 'run', role: 'approval' as const, requestId: 'run-tests', text: 'pnpm test' }]] } });

test('a root shell approval draws the literal command, not just its inferred label', async () => {
  const command = "find /work -name '*.md' -delete";
  const world = await launchChat({ parent: () => parent(false, value => ({ ...value, session: { ...value.session, blocks: [...value.session.blocks ?? [], { id: 'literal', role: 'tool', title: 'Find *.md', preview: { kind: 'shell', command }, approval: { requestId: 'literal' } }] } })) });
  await world.openChat('parent');
  expect(transcript().getByText(command)).toBeOnTheScreen();
});

// Owner report 2026-10-23: a question the agent asks stays last, right above the composer, until it
// is answered. Defect: the turn's open question or approval renders inside its turn, so a report
// that arrives for the waiting session lands under it and the card scrolls out of reach.
test.each(['question', 'approval'] as const)('an open %s renders after a report that arrives behind it', async request => {
  const world = await launchChat({ parent: () => parent(false, waitsOn(request)) });
  await world.openChat('parent');
  const card = transcript().getByLabelText(request === 'question' ? 'Question' : 'Approval');
  const report = transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done, queued' });
  expect(place(transcript().getByText('Started the worker.'))).toBeLessThan(place(report));
  expect(place(report)).toBeLessThan(place(card));
});

// Review L1, the rule the desktop shares (core `runningTurnStart`). Defect: an approval an older
// turn left undecided pins under the running turn, though no decision can reach it any more.
test('an approval an older turn left undecided keeps its place in that turn', async () => {
  const stale = (value: HostSession): HostSession => ({ ...value, session: { ...value.session, blocks: [
    { id: 'old', role: 'user', text: 'Run the old checks', startedAt: 500, turn: { runId: 'old', state: 'interrupted' } },
    { id: 'stale', role: 'approval', requestId: 'stale', text: 'pnpm check' },
    ...value.session.blocks!,
  ] } });
  const world = await launchChat({ parent: () => parent(false, stale) });
  await world.openChat('parent');
  const card = within(screen.getByTestId('turn:agent:old')).getByLabelText('Approval');
  expect(place(card)).toBeLessThan(place(transcript().getByRole('button', { name: 'Report from Polish the session sidebar, Done, queued' })));
  expect(transcript().getAllByLabelText('Approval')).toHaveLength(1);
});

// Correction 2. Defects: the composer's queue offers Steer or the actions sheet on the user's own
// message whose delivery is uncertain, which the machine refuses, or no Discard; it, or the
// transcript, offers a Resume the machine refuses while an uncertain message holds the queue.
test.each(['own-lost', 'agent-lost'] as const)("with %s uncertain, the composer's queue offers only Discard on it and nothing offers Resume", async lost => {
  const held = (): HostSession => {
    const value = child();
    return { ...value, status: 'idle', runId: null, session: { ...value.session, busy: false, parentSessionId: undefined, queueStatus: 'paused', queuePause: 'stopped', uncertainQueueIds: [lost], queuedMessages: [
      { id: 'own-lost', text: 'My lost steer', followUp: 'steer', attachments: [] },
      { id: 'agent-lost', text: 'raw', agentMessages: [{ version: 1, kind: 'message', from: 'session-rich', to: 'child', body: 'Also check the docs.' }], followUp: 'steer', attachments: [] },
      { id: 'own-ok', text: 'My follow-up', attachments: [] },
    ] } };
  };
  const world = await launchChat({ child: held });
  await world.openChat('child');
  expect(composer().getByText('Queue paused: discard the uncertain message to resume')).toBeOnTheScreen();
  expect(screen.queryByRole('button', { name: 'Resume the queue' })).not.toBeOnTheScreen();
  expect(screen.getAllByText('Delivery uncertain')).toHaveLength(1);
  expect(composer().getByRole('button', { name: 'Steer: My follow-up' })).toBeOnTheScreen();
  if (lost === 'own-lost') {
    expect(composer().queryByRole('button', { name: 'Steer: My lost steer' })).not.toBeOnTheScreen();
    expect(composer().queryByRole('button', { name: 'My lost steer, actions' })).not.toBeOnTheScreen();
    await act(async () => { fireEvent.press(composer().getByRole('button', { name: 'Discard: My lost steer' })); });
  } else {
    await act(async () => { fireEvent.press(transcript().getByRole('button', { name: 'Discard' })); });
  }
  await settle(world.scheduler);
  expect(world.called('sessions.queue.remove').map(call => call.params)).toEqual([{ sessionId: 'child', queueId: lost }]);
});

// Correction 3, N2. Defects: discarding the user's own uncertain message throws its text away, so
// it can't be sent again; or it overwrites what the user is typing.
test.each(['', 'Typing here'])("discarding the user's own uncertain message with %j typed gives its text back", async typed => {
  const held = (): HostSession => {
    const value = child();
    return { ...value, status: 'idle', runId: null, session: { ...value.session, busy: false, parentSessionId: undefined, queueStatus: 'paused', uncertainQueueIds: ['own-lost'], queuedMessages: [
      { id: 'own-lost', text: 'My lost steer', followUp: 'steer', attachments: [] },
    ] } };
  };
  jest.mocked(Clipboard.setStringAsync).mockClear();
  const world = await launchChat({ child: held });
  await world.openChat('child');
  if (typed) await fireEvent.changeText(screen.getByLabelText('Message'), typed);
  await act(async () => { fireEvent.press(composer().getByRole('button', { name: `${typed ? 'Copy and discard' : 'Discard'}: My lost steer` })); });
  await settle(world.scheduler);
  expect(world.called('sessions.queue.remove').map(call => call.params)).toEqual([{ sessionId: 'child', queueId: 'own-lost' }]);
  expect(screen.getByLabelText('Message').props.value).toBe(typed || 'My lost steer');
  if (typed) expect(Clipboard.setStringAsync).toHaveBeenCalledWith('My lost steer');
  else expect(Clipboard.setStringAsync).not.toHaveBeenCalled();
});

// Correction 4. Defects: Discard brings back the text but loses the attachments; or, while the user
// types, it drops them without saying so first.
test.each(['', 'Typing here'])("discarding the user's own uncertain message with %j typed keeps its attachments or says first that they go", async typed => {
  const held = (): HostSession => {
    const value = child();
    return { ...value, status: 'idle', runId: null, session: { ...value.session, busy: false, parentSessionId: undefined, queueStatus: 'paused', uncertainQueueIds: ['own-lost'], queuedMessages: [
      { id: 'own-lost', text: 'My lost steer', followUp: 'steer', attachments: [{ blobId: 'fake-blob', name: 'notes.txt', mimeType: 'text/plain', kind: 'file', size: 4 }] },
    ] } };
  };
  jest.mocked(Clipboard.setStringAsync).mockClear();
  const world = await launchChat({ child: held });
  await world.openChat('child');
  if (typed) await fireEvent.changeText(screen.getByLabelText('Message'), typed);
  await act(async () => { fireEvent.press(composer().getByRole('button', { name: `${typed ? 'Copy text, drop 1 attachment' : 'Discard'}: My lost steer` })); });
  await settle(world.scheduler);
  expect(world.called('sessions.queue.remove').map(call => call.params)).toEqual([{ sessionId: 'child', queueId: 'own-lost' }]);
  expect(screen.getByLabelText('Message').props.value).toBe(typed || 'My lost steer');
  if (typed) {
    expect(Clipboard.setStringAsync).toHaveBeenCalledWith('My lost steer');
    expect(screen.queryByRole('button', { name: 'Remove notes.txt' })).toBeNull();
  } else expect(screen.getByRole('button', { name: 'Remove notes.txt' })).toBeTruthy();
});
