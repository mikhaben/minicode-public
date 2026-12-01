import 'expo';
import * as DocumentPicker from 'expo-document-picker';
import '../app/runtime';
import { act, fireEvent, screen, within } from '@testing-library/react-native';
import { fireGestureHandler, getByGestureTestId } from 'react-native-gesture-handler/jest-utils';
import { Gesture, type PanGesture, type TapGesture } from 'react-native-gesture-handler';
import type { AgentMessage, HostSession } from '@minicode/protocol';
import { navigationRef } from '../app/AppNavigator';
import { disposeMachineData } from '../data/sourceData';
import { loadPrefsSync, prefsSnapshot, updatePrefs } from '../data/prefs';
import { launchChat } from '../testing/chatWorld';
import { presentSheets, settle } from '../testing/home';
import { presentedSheets } from '@minicode/modals/testing';
import { closeSheet } from '../sheets/sheetContext';
import type { ComposerSheets } from '../chat/Composer';

let mockFreeze: { value: boolean };
let mockSheets: ComposerSheets;
jest.mock('../chat/Transcript', () => {
  const actual = jest.requireActual<typeof import('../chat/Transcript')>('../chat/Transcript');
  const React = jest.requireActual<typeof import('react')>('react');
  return { ...actual, Transcript: (props: Parameters<typeof actual.Transcript>[0]) => {
    mockFreeze = props.inputs.freeze;
    return React.createElement(actual.Transcript, props);
  } };
});
jest.mock('../chat/Composer', () => {
  const actual = jest.requireActual<typeof import('../chat/Composer')>('../chat/Composer');
  const React = jest.requireActual<typeof import('react')>('react');
  return { ...actual, Composer: (props: Parameters<typeof actual.Composer>[0]) => {
    mockSheets = props.sheets;
    return React.createElement(actual.Composer, props);
  } };
});

const ATLAS = 'project-atlas';
/** The sessions the app opened a `session` topic for since subscription `from`, by id. */
const followed = (world: Awaited<ReturnType<typeof launchChat>>, from: number) => new Set(world.subscribes.slice(from).flatMap(entry => entry.topic === 'session' ? [(entry.params as { sessionId: string }).sessionId] : []));

beforeEach(() => { jest.useFakeTimers(); loadPrefsSync(); });
afterEach(() => { disposeMachineData(); jest.runOnlyPendingTimers(); jest.useRealTimers(); });

test.each(['ordinary', 'after-close'] as const)('a %s chat request closed before presentation releases only its own freeze', async kind => {
  const world = await launchChat();
  await world.openChat('session-2');
  let done = false;
  await act(async () => {
    const waiting = kind === 'ordinary' ? mockSheets.access('supervised') : mockSheets.open('attach', { mcp: false });
    void waiting.then(() => { done = true; });
    await Promise.resolve(); await Promise.resolve();
    closeSheet();
  });
  expect(done).toBe(true);
  expect(mockFreeze.value).toBe(false);
  await presentSheets();
  expect(presentedSheets()).toHaveLength(0);
});

test.each(['ordinary', 'after-close'] as const)('a duplicate %s request cannot unfreeze the active original sheet', async kind => {
  const world = await launchChat();
  await world.openChat('session-2');
  const open = () => kind === 'ordinary' ? mockSheets.access('supervised') : mockSheets.open('attach', { mcp: false });
  await act(async () => { void open(); });
  await presentSheets();
  expect(mockFreeze.value).toBe(true);
  let duplicateDone = false;
  await act(async () => { void open().then(() => { duplicateDone = true; }); });
  expect(duplicateDone).toBe(true);
  expect(mockFreeze.value).toBe(true);
  await act(async () => closeSheet());
  expect(mockFreeze.value).toBe(false);
});

test('the attach flow waits for dismissal before opening the native file picker', async () => {
  const picker = jest.spyOn(DocumentPicker, 'getDocumentAsync').mockResolvedValue({ canceled: true, assets: null });
  const world = await launchChat();
  await world.openChat('session-2');
  await fireEvent.press(screen.getByRole('button', { name: 'Attach' }));
  await presentSheets();
  const sheet = presentedSheets()[0];
  const finish = sheet.dismiss.getMockImplementation()!;
  sheet.dismiss.mockImplementation(() => {});
  await fireEvent.press(screen.getByRole('button', { name: 'Files' }));
  expect(picker).not.toHaveBeenCalled();
  expect(mockFreeze.value).toBe(true);
  await act(async () => finish());
  expect(mockFreeze.value).toBe(false);
  expect(picker).toHaveBeenCalledTimes(1);
  picker.mockRestore();
});

// D237 placement and row status. Defects: a child lands under the turn after the one that started
// it, a settled child opens its session, an agent's report shows as a bubble or vanishes, or its
// reply merges into the earlier turn. A rowed agent's report draws no separate row or chevron.
test("a parent's agents sit under the turn that started them, and only the running one is followed", async () => {
  const world = await launchChat({}, { scenario: 'agents' });
  // Home loads its top rows in the background; only what the chat opens counts here.
  const before = world.subscribes.length;
  await world.openChat('agent-parent', ATLAS);
  await settle(world.scheduler);
  const first = within(screen.getByTestId('agents:0'));
  expect(first.getAllByRole('button').map(row => row.props.accessibilityLabel)).toEqual(['Token fixer, Done', 'Docs updater, Waiting for approval…']);
  expect(screen.queryByTestId('agents:1')).toBeNull();
  expect(within(screen.getByTestId('agents:2')).getByRole('button').props.accessibilityLabel).toBe('Test writer, Exploring project…');
  const subscribed = followed(world, before);
  // The running agent for its live words, the waiting one for its request's card; the settled one not at all.
  expect(subscribed.has('agent-test-writer')).toBe(true);
  expect(subscribed.has('agent-docs-updater')).toBe(true);
  expect(subscribed.has('agent-token-fixer')).toBe(false);
  // The report is its collapsed row, not a bubble; its reply keeps its own turn, between the first turn's rows and the third's.
  expect(screen.queryByText(/<minicode/)).toBeNull();
  expect(screen.queryByText('Token refresh now retries once on a 401; the race is fixed.')).toBeNull();
  expect(within(screen.getByTestId('turn:user:agent-parent-report')).queryByRole('button')).toBeNull();
  const ids = screen.getAllByTestId(/^turn:/).map(item => item.props.testID);
  expect(ids.indexOf('turn:agent:agent-parent-report')).toBe(ids.indexOf('turn:user:agent-parent-report') + 1);
  expect(screen.getByText(/^Token fixer is done/)).toBeTruthy();
  expect(screen.queryByRole('button', { name: /^Reply from/ })).toBeNull();
  await fireEvent.press(screen.getByRole('button', { name: 'Token fixer, Done' }));
  expect(navigationRef.getCurrentRoute()?.params).toMatchObject({ sessionId: 'agent-token-fixer', projectId: ATLAS });
});

// Owner 2026-10-24: a report updates its sender's row however late it arrives.
test("a late report updates its sender's row", async () => {
  const T = 1791460500000;
  const outcome: AgentMessage = { version: 1, kind: 'outcome', status: 'settled', from: 'agent-token-fixer', to: 'agent-parent', body: 'The race is fixed.' };
  const parent = (): HostSession => ({
    app: 'minicode', projectId: ATLAS, revision: 1, status: 'idle', createdAt: T, updatedAt: T + 36000,
    session: { id: 'agent-parent', cwd: '/Users/demo/code/atlas', harness: 'claude', model: 'claude:opus-5-5', modelSettings: {}, runtimeMode: 'supervised', title: 'Harden token refresh', blocks: [
      { id: 'ask', role: 'user', text: 'Fix the race.', turn: { runId: 'run-1', state: 'settled' }, startedAt: T + 1000, durationMs: 1000 },
      { id: 'ask-reply', role: 'assistant', text: 'Started Token fixer.' },
      { id: 'more', role: 'user', text: 'Anything else?', turn: { runId: 'run-2', state: 'settled' }, startedAt: T + 15000, durationMs: 1000 },
      { id: 'more-reply', role: 'assistant', text: 'Waiting on it.' },
      { id: 'report', role: 'user', text: '<minicode>', agentMessages: [outcome], turn: { runId: 'run-3', state: 'settled' }, startedAt: T + 20000, durationMs: 1000 },
      { id: 'report-reply', role: 'assistant', text: 'It is done.' },
    ] },
  });
  const world = await launchChat({ 'agent-parent': parent }, { scenario: 'agents' });
  await world.openChat('agent-parent', ATLAS);
  await settle(world.scheduler);
  expect(screen.queryByRole('button', { name: /^Reply from/ })).toBeNull();
  const report = within(screen.getByTestId('turn:user:report'));
  expect(report.queryByRole('button')).toBeNull();
  expect(screen.getByRole('button', { name: 'Token fixer, Done' })).toBeOnTheScreen();
  const next = parent();
  await act(async () => world.resnapshot({ ...next, revision: 2, session: { ...next.session, blocks: [
    ...next.session.blocks!,
    { id: 'report-2', role: 'user', text: '<minicode>', agentMessages: [outcome], acceptedAt: T + 40000 },
  ] } }, '2'));
  await settle(world.scheduler);
  expect(screen.getByRole('button', { name: 'Token fixer, Done' })).toBeOnTheScreen();
  expect(screen.queryByRole('button', { name: /^Report from Token fixer/ })).toBeNull();
});

// A report on its way into a running turn updates its existing row, but a held or uncertain
// report must stay reachable so Discard can release the queue.
test.each(['steering', 'paused', 'uncertain'] as const)('a rowed report is visible only when held or uncertain (%s)', async state => {
  const value = (): HostSession => ({
    app: 'minicode', projectId: ATLAS, revision: 1, createdAt: 1791460500000, updatedAt: 1791460540000,
    status: state === 'steering' ? 'running' : 'idle', runId: state === 'steering' ? 'parent-run' : null,
    session: { id: 'agent-parent', cwd: '/Users/demo/code/atlas', harness: 'claude', model: 'claude:opus-5-5', modelSettings: {}, runtimeMode: 'supervised', title: 'Parent',
      busy: state === 'steering', queueStatus: 'paused', uncertainQueueIds: state === 'uncertain' ? ['held-report'] : [],
      blocks: [{ id: 'ask', role: 'user', text: 'Fix the race', startedAt: 1791460501000, turn: { runId: 'parent-run', state: state === 'steering' ? 'running' : 'stopped' } }],
      queuedMessages: [{ id: 'held-report', text: '<minicode>', attachments: [], followUp: 'steer',
        agentMessages: [{ version: 1, kind: 'outcome', from: 'agent-token-fixer', to: 'agent-parent', body: 'Done.', status: 'settled' }] }],
    },
  });
  const world = await launchChat({ 'agent-parent': value }, { scenario: 'agents' });
  await world.openChat('agent-parent', ATLAS);
  const tx = within(screen.getByTestId('transcript'));
  expect(tx.getByRole('button', { name: 'Token fixer, Done' })).toBeOnTheScreen();
  expect(!!tx.queryByRole('button', { name: /^Report from Token fixer/ })).toBe(state !== 'steering');
  expect(!!tx.queryByRole('button', { name: 'Discard' })).toBe(state !== 'steering');
});

// Child sessions keep their parent identity but expose the normal composer, without Operator.
test("an agent's thread has a composer, names its parent and shows its task from the parent", async () => {
  const world = await launchChat({}, { scenario: 'agents' });
  await world.openChat('agent-token-fixer', ATLAS);
  expect(screen.getByLabelText('Message')).toBeOnTheScreen();
  expect(screen.getByLabelText('Session details').props.accessibilityHint).toBe('Token fixer');
  expect(screen.getAllByText('Harden token refresh').length).toBeGreaterThan(0);
  expect(screen.getByRole('button', { name: 'Message from Harden token refresh' })).toBeOnTheScreen();
  expect(screen.getByText('Fix the token refresh race in src/auth/refresh.ts.')).toBeTruthy();
  expect(screen.queryByText(/<minicode/)).toBeNull();
  expect(screen.queryByTestId('agent-runtime')).toBeNull();
  expect(screen.getByRole('button', { name: 'Model: Claude Opus 5.5' })).toBeOnTheScreen();
  // Its own agent, the grandchild, waits on a question.
  expect(screen.getByRole('button', { name: 'Fixture builder, Asking a question…' })).toBeTruthy();
  await fireEvent.press(screen.getByRole('button', { name: 'Message from Harden token refresh' }));
  await settle(world.scheduler);
  expect(navigationRef.getCurrentRoute()?.params).toMatchObject({ sessionId: 'agent-parent', projectId: ATLAS });
});

test("a child can retry its failed turn without losing its draft", async () => {
  await updatePrefs({ undoSend: false });
  const failed = (): HostSession => ({
    app: 'minicode', projectId: ATLAS, revision: 1, createdAt: 0, updatedAt: 1000, status: 'idle',
    session: { id: 'agent-token-fixer', title: 'Token fixer', parentSessionId: 'agent-parent', cwd: '/Users/demo/code/atlas',
      harness: 'claude', model: 'claude:opus-5-5', modelSettings: {}, runtimeMode: 'supervised', blocks: [
        { id: 'failed', role: 'user', text: 'Check the token race', startedAt: 1000, turn: { runId: 'failed-run', state: 'failed', error: 'Mock failure' } },
      ] },
  });
  const world = await launchChat({ 'agent-token-fixer': failed }, { scenario: 'agents' });
  await world.openChat('agent-token-fixer', ATLAS);
  await fireEvent.changeText(screen.getByLabelText('Message'), 'Keep this draft');
  await fireEvent.press(within(screen.getByLabelText('Turn failed')).getByRole('button', { name: 'Retry' }));
  await settle(world.scheduler);
  expect(world.called('sessions.send').map(call => call.params)).toEqual([{ sessionId: 'agent-token-fixer', text: 'Check the token race', followUp: 'steer' }]);
  expect(screen.getByLabelText('Message')).toHaveDisplayValue('Keep this draft');
});

// A mounted composer is not enough: child dispatch must reach the daemon, for either follow-up policy.
test.each(['steer', 'queue'] as const)("a child can %s and stop its running turn", async followUp => {
  await updatePrefs({ followUp, undoSend: false });
  const world = await launchChat({}, { scenario: 'agents' });
  await world.openChat('agent-test-writer', ATLAS);
  await fireEvent.changeText(screen.getByLabelText('Message'), 'Check the boundary case');
  await fireEvent.press(screen.getByRole('button', { name: 'Send' }));
  await settle(world.scheduler);
  expect(world.called(followUp === 'steer' ? 'sessions.steer' : 'sessions.queue').map(call => call.params)).toEqual([
    { sessionId: 'agent-test-writer', text: 'Check the boundary case', ...(followUp === 'queue' ? { followUp } : {}) },
  ]);
  await fireEvent.press(screen.getByRole('button', { name: 'Stop' }));
  await settle(world.scheduler);
  expect(world.called('sessions.cancel').map(call => call.params)).toEqual([{ sessionId: 'agent-test-writer', runId: 'run-agent-test-writer' }]);
});

test('a child configures its chosen model before sending, and never offers Operator', async () => {
  await updatePrefs({ undoSend: false });
  const world = await launchChat({}, { scenario: 'agents' });
  await world.openChat('agent-token-fixer', ATLAS);
  await fireEvent.press(screen.getByRole('button', { name: 'Attach' }));
  await presentSheets(); await settle(world.scheduler);
  expect(screen.queryByRole('button', { name: 'Operator' })).toBeNull();
  await act(async () => closeSheet());
  await presentSheets();
  await fireEvent.press(screen.getByRole('button', { name: 'Model: Claude Opus 5.5' }));
  await presentSheets(); await settle(world.scheduler);
  await fireEvent.press(screen.getByRole('radio', { name: 'Codex' }));
  await fireEvent.press(screen.getByRole('radio', { name: 'GPT-5.4, codex' }));
  await settle(world.scheduler);
  await fireEvent.changeText(screen.getByLabelText('Message'), 'Try this model');
  await fireEvent.press(screen.getByRole('button', { name: 'Send' }));
  await settle(world.scheduler);
  const writes = world.calls.filter(call => call.method === 'sessions.configure' || call.method === 'sessions.send');
  expect(writes.map(call => call.method)).toEqual(['sessions.configure', 'sessions.send']);
  expect(writes[0]!.params).toMatchObject({ sessionId: 'agent-token-fixer', harness: 'codex', model: 'codex:gpt-5.4' });
  expect(writes[1]!.params).toMatchObject({ sessionId: 'agent-token-fixer', text: 'Try this model' });
});

// R7: the Operator chat shows the requests of the sessions it drives. Defect: the chat never asks
// the index which sessions its Operator drives, so a driven session's request reaches only its own chat.
test("an Operator's chat shows a request of the session it watches, labelled by its project", async () => {
  const world = await launchChat({}, { scenario: 'agents' });
  await world.source.call('sessions.send', { sessionId: 'session-rich', text: 'question' });
  await settle(world.scheduler, 360);
  await world.openChat('agent-operator', 'project-notes');
  await settle(world.scheduler);
  expect(screen.getByText('minicode · Polish the session sidebar')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Allow' })).toBeEnabled();
});

// Owner 2026-10-13: the agents bubble. Defects: it shows on a chat without agents, the tap opens
// nothing or another sheet, or a drag's corner is lost.
test("a parent's chat floats its agents, whose tap opens the agents sheet and whose drag keeps its corner", async () => {
  const world = await launchChat({}, { scenario: 'agents' });
  await world.openChat('agent-parent', ATLAS);
  await settle(world.scheduler);
  expect(screen.getByTestId('agent-bubble').props.accessibilityLabel).toBe('Agents, 1 working');
  await act(async () => { fireGestureHandler<TapGesture>(getByGestureTestId('agent-bubble tap')); });
  await presentSheets(); await settle(world.scheduler);
  expect(screen.getByTestId('agents-sheet')).toBeTruthy();
  // The sheet draws over the transcript, which has the same row.
  await fireEvent.press(screen.getByRole('button', { name: 'Docs updater, Waiting for approval' }));
  await presentSheets(); await settle(world.scheduler);
  expect(screen.queryByTestId('agents-sheet')).toBeNull();
  expect(navigationRef.getCurrentRoute()?.params).toMatchObject({ sessionId: 'agent-docs-updater', projectId: ATLAS });
  // An agent without agents of its own has no bubble.
  expect(screen.queryByTestId('agent-bubble')).toBeNull();

  expect(prefsSnapshot().prefs.agentBubble).toBe('top-left');
  await act(async () => { navigationRef.goBack(); });
  await settle(world.scheduler);
  await act(async () => { fireGestureHandler<PanGesture>(getByGestureTestId('agent-bubble drag'), [{ translationX: 0, translationY: 0 }, { translationX: 700, translationY: 1300 }]); jest.runAllTicks(); });
  expect(prefsSnapshot().prefs.agentBubble).toBe('bottom-right');
  // And it is on disk.
  await act(async () => { loadPrefsSync(); });
  expect(prefsSnapshot().prefs.agentBubble).toBe('bottom-right');
});

// D108. Defect: every list update of an agent, though it changes nothing the bubble draws, re-renders
// the bubbles and rebuilds their gestures, which the gesture handler then attaches again.
test("an agent's update that changes nothing the bubble draws leaves its gestures alone", async () => {
  const world = await launchChat({}, { scenario: 'agents' });
  await world.openChat('agent-parent', ATLAS);
  await settle(world.scheduler);
  const pans = jest.spyOn(Gesture, 'Pan');
  await act(async () => { await world.source.call('sessions.update', { projectId: ATLAS, sessionId: 'agent-token-fixer', title: 'Token mender' }); });
  await settle(world.scheduler);
  expect(screen.getByRole('button', { name: 'Token mender, Done' })).toBeTruthy();
  expect(screen.getByTestId('agent-bubble').props.accessibilityLabel).toBe('Agents, 1 working');
  expect(pans).not.toHaveBeenCalled();
});

// Owner 2026-10-23: on the phone the bubble is the only way to the agents sheet, so with no agent
// working it stays. Defects: it hides, or counts a working agent while one only waits on the owner.
test('with no workers the pill stays and counts the agent waiting on the owner, beside pending interaction and transcript history access', async () => {
  const world = await launchChat({}, { scenario: 'agents' });
  await world.source.call('sessions.cancel', { sessionId: 'agent-test-writer' });
  await world.openChat('agent-parent', ATLAS);
  await settle(world.scheduler);
  expect(screen.getByTestId('agent-bubble').props.accessibilityLabel).toBe('Agents, 1 waiting for you');
  expect(screen.getByRole('button', { name: 'Docs updater, Waiting for approval…' })).toBeTruthy();
  expect(screen.getAllByRole('button', { name: 'Allow' }).length).toBeGreaterThan(0);
  await fireEvent.press(screen.getByRole('button', { name: 'Token fixer, Done' }));
  expect(navigationRef.getCurrentRoute()?.params).toMatchObject({ sessionId: 'agent-token-fixer', projectId: ATLAS });
});

// Mockup 05 · Crew. Defects: a Claude Code run joins neither the bubble nor its turn's rows, or its
// row opens nothing or another page, or the run's page does not go back to the chat.
test("a harness's own run floats in the bubble and sits in its turn, and its row opens its read-only page", async () => {
  const session = (): HostSession => ({
    app: 'minicode', projectId: 'project-minicode', revision: 1, status: 'running', runId: 'run-1', createdAt: 1791460800000, updatedAt: 1791460900000,
    session: { id: 'session-2', cwd: '/Users/demo/code/minicode', harness: 'claude', model: 'claude:opus-5-5', modelSettings: {}, runtimeMode: 'supervised', title: 'Fix ticket refresh race', busy: true, blocks: [
      { id: 'ask', role: 'user', text: 'Find every refresh path.', turn: { runId: 'run-1', state: 'running' }, startedAt: 1791460850000 },
      { id: 'run-trace', role: 'tool', title: 'Task: Trace ticket refresh paths', kind: 'task', status: 'in_progress', agentRun: { name: 'Trace ticket refresh paths', model: 'claude-haiku-4-5', steps: [{ id: 'step', kind: 'tool', text: 'Read src/auth.ts', toolKind: 'read', status: 'in_progress' }] } },
    ] },
  });
  const world = await launchChat({ 'session-2': session });
  await world.openChat('session-2');
  expect(screen.getByTestId('agent-bubble').props.accessibilityLabel).toBe('Agents, 1 working');
  await fireEvent.press(within(screen.getByTestId('agents:0')).getByRole('button', { name: 'Trace ticket refresh paths, Reading file…' }));
  await settle(world.scheduler);
  expect(navigationRef.getCurrentRoute()).toMatchObject({ name: 'Run', params: { sessionId: 'session-2', runId: 'run-trace' } });
  expect(screen.getByRole('header', { name: 'Trace ticket refresh paths' })).toBeOnTheScreen();
  await act(async () => { navigationRef.goBack(); });
  await settle(world.scheduler);
  expect(navigationRef.getCurrentRoute()?.name).toBe('Chat');
});
