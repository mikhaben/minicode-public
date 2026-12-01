import 'expo';
import '../../app/runtime';
import { AppState } from 'react-native';
import { act, renderHook } from '@testing-library/react-native';
import { WORK_HOLD_MS } from '@minicode/core';
import type { SessionRow } from '@minicode/core';
import type { HomeItem, HomeRow, SessionIndex } from '../../data/sessionIndex';
import { bindClock } from '../../motion/clock';
import { useHomeItems } from './useHomeItems';

const empty = new Set<string>();
function row(id: string, machine = 'local', patch: Partial<SessionRow> = {}): HomeRow {
  return { kind: 'row', key: `${machine}\np:${id}`, machine, fresh: true, session: {
    id, projectId: 'p', cwd: '/tmp/p', harness: 'codex', model: 'gpt-5', runtimeMode: 'supervised',
    title: id, revision: 1, createdAt: 0, updatedAt: 100, seenAt: 100, status: 'running',
    latestTurn: { runId: id, state: 'running' }, ...patch,
  } };
}
function fixture(initial: HomeRow[]) {
  let rows = initial;
  let version = 0;
  const indexes = [...new Set(initial.map(item => item.machine))].map(machineKey => ({
    machineKey, getRowItems: () => rows.filter(item => item.machine === machineKey), getFlatRows: () => rows.filter(item => item.machine === machineKey),
    getProjects: () => [{ id: 'p', cwd: '/tmp/p', name: 'Project' }], getVersion: () => version,
  } as unknown as SessionIndex));
  return { indexes, update(next: HomeRow[]) { rows = next; version++; } };
}
const ids = (items: readonly HomeItem[]) => items.flatMap(item => item.kind === 'row' ? [`${item.machine}:${item.session.id}`] : []);

beforeEach(() => jest.useFakeTimers({ now: 0 }));
afterEach(() => jest.useRealTimers());

// A token's updatedAt must not reshuffle two working Home rows on every index event.
test('rapid activity keeps positions and live row data', async () => {
  const a = row('a'); const b = row('b');
  const world = fixture([a, b]);
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
  world.update([a, { ...b, session: { ...b.session, updatedAt: 101 } }]);
  await rerender({});
  expect(ids(result.current)).toEqual(['local:a', 'local:b']);
  expect(result.current.find(item => item.kind === 'row' && item.session.id === 'b')).toMatchObject({ session: { updatedAt: 101 } });
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS * 2); });
  expect(ids(result.current)).toEqual(['local:a', 'local:b']);
});

// A status transition moves groups only at the hold deadline, never delaying row status or requests.
test('coalesces continuous transitions without starving and pauses through a touch', async () => {
  const a = row('a'); const b = row('b');
  const world = fixture([a, b]);
  let paused = false;
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty, paused));
  const change = async (needsInput: boolean) => {
    world.update([a, { ...b, session: { ...b.session, needsInput, status: needsInput ? 'idle' : 'running' } }]);
    await rerender({});
  };
  await change(true);
  expect(ids(result.current)).toEqual(['local:a', 'local:b']);
  expect(result.current.find(item => item.kind === 'row' && item.session.id === 'b')).toMatchObject({ session: { needsInput: true } });
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS / 2); });
  await change(false);
  await change(true);
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS / 2); });
  expect(ids(result.current)).toEqual(['local:b', 'local:a']);
  paused = true;
  await rerender({});
  await change(false);
  world.update([{ ...a, session: { ...a.session, needsInput: true } }, b]);
  await rerender({});
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS * 2); });
  expect(ids(result.current)).toEqual(['local:b', 'local:a']);
  paused = false;
  await rerender({});
  expect(ids(result.current)).toEqual(['local:a', 'local:b']);
});

// Held positions must not hide additions, retain removals, merge remote ids, or delay a search/filter.
test('search, pinning, membership and remote routing remain immediate during a hold', async () => {
  const a = row('same'); const remote = row('same', 'remote');
  const world = fixture([a, remote]);
  let query = ''; let scope: { machine?: string } = {};
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, query, scope, empty, true));
  expect(ids(result.current)).toEqual(['local:same', 'remote:same']);
  const added = row('added', 'remote', { pinned: true });
  world.update([a, added]);
  await rerender({});
  expect(ids(result.current)).toEqual(['remote:added', 'local:same']);
  scope = { machine: 'local' };
  await rerender({});
  expect(ids(result.current)).toEqual(['remote:added', 'local:same']);
  query = 'notfound';
  await rerender({});
  expect(result.current).toEqual([]);
  query = 'same';
  await rerender({});
  expect(ids(result.current)).toEqual(['local:same']);
});

test('equal raw session ids on different machines hold and enter priority groups independently', async () => {
  const local = row('same', 'local', { updatedAt: 101 });
  const remote = row('same', 'remote', { updatedAt: 100 });
  const world = fixture([local, remote]);
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
  world.update([local, { ...remote, session: { ...remote.session, needsInput: true } }]);
  await rerender({});
  expect(ids(result.current)).toEqual(['local:same', 'remote:same']);
  expect(result.current.find(item => item.kind === 'row' && item.machine === 'remote')).toMatchObject({ session: { needsInput: true } });
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(ids(result.current)).toEqual(['remote:same', 'local:same']);
  world.update([{ ...local, session: { ...local.session, needsInput: true } }, remote]);
  await rerender({});
  expect(ids(result.current)).toEqual(['remote:same', 'local:same']);
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(ids(result.current)).toEqual(['local:same', 'remote:same']);
});

test.each(['pending', 'settling'] as const)('unmount cancels the %s placement timer and a new Home starts from live values', async phase => {
  const a = row('a'); const b = row('b');
  const world = fixture([a, b]);
  const view = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
  world.update([a, { ...b, session: { ...b.session, needsInput: true } }]);
  await view.rerender({});
  if (phase === 'settling') await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  jest.runAllTicks();
  expect(jest.getTimerCount()).toBeGreaterThan(0);
  await view.unmount();
  // Fake-timer counts include React's queued microtasks as well as placement timeouts.
  jest.runAllTicks();
  expect(jest.getTimerCount()).toBe(0);
  const next = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
  expect(ids(next.result.current)).toEqual(['local:b', 'local:a']);
});

// Unread completed work is not a human request; Finished precedes Working without changing live status.
test('finished precedes working and failed transitions keep their live content while placement holds', async () => {
  const working = row('working');
  const done = row('done', 'remote', { status: 'idle', latestTurn: { runId: 'done', state: 'settled' }, seenAt: 0 });
  const world = fixture([done, working]);
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
  expect(ids(result.current)).toEqual(['remote:done', 'local:working']);
  expect(result.current.every(item => item.kind === 'row')).toBe(true);
  world.update([working, { ...done, session: { ...done.session, latestTurn: { runId: 'failed', state: 'failed' } } }]);
  await rerender({});
  expect(ids(result.current)).toEqual(['remote:done', 'local:working']);
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(ids(result.current)).toEqual(['remote:done', 'local:working']);
  world.update([working, { ...done, session: { ...done.session, status: 'running' } }]);
  await rerender({});
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(result.current.every(item => item.kind === 'row')).toBe(true);
  expect(ids(result.current)).toEqual(['remote:done', 'local:working']);
});

// Hidden machines must share the same hold, rather than starting a fresh order when revealed.
test('holds working-to-idle placement for hidden rows and starts an empty feed in recency order', async () => {
  const a = row('a', 'local', { updatedAt: 101 }); const b = row('b', 'remote', { updatedAt: 102 });
  const world = fixture([a, b]);
  world.update([]);
  let scope: { machine?: string } = { machine: 'local' };
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', scope, empty));
  expect(result.current).toEqual([]);
  world.update([a, b]);
  await rerender({});
  scope = {};
  await rerender({});
  expect(ids(result.current)).toEqual(['remote:b', 'local:a']);
  scope = { machine: 'local' };
  await rerender({});
  world.update([a, { ...b, session: { ...b.session, status: 'idle', seenAt: 200, latestTurn: { runId: 'b', state: 'settled' } } }]);
  await rerender({});
  scope = {};
  await rerender({});
  expect(ids(result.current)).toEqual(['remote:b', 'local:a']);
  expect(result.current.find(item => item.kind === 'row' && item.session.id === 'b')).toMatchObject({ session: { status: 'idle' } });
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(ids(result.current)).toEqual(['local:a', 'remote:b']);
  expect(result.current.every(item => item.kind === 'row')).toBe(true);
});

// Project mode must use the same machine-qualified placement history as Priority, before filtering.
test.each(['projects', 'priority'] as const)('%s preserves groups through activity, arrivals, search, collapse and view switches', async initialView => {
  const a = row('same', 'local', { updatedAt: 20, pinned: true });
  const b = row('same', 'remote', { updatedAt: 10, pinned: true });
  const idle = row('idle', 'local', { status: 'idle', seenAt: 100, latestTurn: { runId: 'idle', state: 'settled' } });
  const world = fixture([a, b, idle]);
  let view: 'projects' | 'priority' = initialView;
  let query = ''; let collapsed = empty;
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, view, collapsed, query, {}, empty));
  expect(ids(result.current)).toEqual(['local:same', 'remote:same', 'local:idle']);
  world.update([a, { ...b, session: { ...b.session, updatedAt: 1000, backgroundTasks: 2 } }, idle]);
  await rerender({});
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS * 2); });
  expect(ids(result.current)).toEqual(['local:same', 'remote:same', 'local:idle']);
  expect(result.current.find(item => item.kind === 'row' && item.machine === 'remote')).toMatchObject({ session: { updatedAt: 1000, backgroundTasks: 2 } });
  query = 'idle'; collapsed = new Set(['pinned']);
  await rerender({});
  const c = row('c', 'remote', { updatedAt: 0, pinned: true });
  const d = row('d', 'local', { updatedAt: 0, pinned: true });
  world.update([a, b, idle, d, c]);
  await rerender({});
  view = view === 'priority' ? 'projects' : 'priority';
  query = ''; collapsed = empty;
  await rerender({});
  expect(ids(result.current)).toEqual(['local:d', 'remote:c', 'local:same', 'remote:same', 'local:idle']);
  world.update([a, b, { ...idle, session: { ...idle.session, status: 'running', pinned: true } }, d, c]);
  await rerender({});
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(ids(result.current)).toEqual(['local:idle', 'local:d', 'remote:c', 'local:same', 'remote:same']);
});

test.each(['projects', 'priority'] as const)('%s ranks attention, done, working and idle inside and outside Pinned', async view => {
  const sessions = [
    row('idle', 'local', { status: 'idle', latestTurn: { runId: 'idle', state: 'settled' }, updatedAt: 100, seenAt: 100 }),
    row('working', 'local', { status: 'idle', backgroundTasks: 2, latestTurn: { runId: 'old', state: 'settled' }, seenAt: 0 }),
    row('done', 'local', { status: 'idle', latestTurn: { runId: 'done', state: 'settled' }, seenAt: 0 }),
    row('needs', 'local', { needsInput: true }),
  ].flatMap(item => [item, { ...item, key: `local\np:pin-${item.session.id}`, session: { ...item.session, id: `pin-${item.session.id}`, pinned: true } }]);
  const world = fixture(sessions);
  const { result } = await renderHook(() => useHomeItems(world.indexes, view, empty, '', {}, empty));
  expect(ids(result.current)).toEqual([
    'local:pin-needs', 'local:pin-done', 'local:pin-working', 'local:pin-idle',
    'local:needs', 'local:done', 'local:working', 'local:idle',
  ]);
});

// Attention is one logical group, not a recency-sorted needs/failed pair of subgroups.
test.each(['projects', 'priority'] as const)('%s puts new attention first and does not reorder needs/failed members', async view => {
  const failed = row('failed', 'local', { status: 'idle', latestTurn: { runId: 'failed', state: 'failed' }, updatedAt: 20 });
  const needs = row('needs', 'local', { needsInput: true, updatedAt: 10 });
  const world = fixture([failed, needs]);
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, view, empty, '', {}, empty));
  const before = ids(result.current);
  world.update([{ ...failed, session: { ...failed.session, needsInput: true } }, { ...needs, session: { ...needs.session, updatedAt: 1000 } }]);
  await rerender({});
  await act(async () => { jest.advanceTimersByTime(WORK_HOLD_MS); });
  expect(ids(result.current)).toEqual(before);
  world.update([failed, needs, row('new', 'local', { needsInput: true, updatedAt: 0 })]);
  await rerender({});
  expect(ids(result.current)).toEqual(['local:new', ...before]);
});

const MINUTE = 60_000;
function idleAt(id: string, minute: number): HomeRow {
  return row(id, 'local', { status: 'idle', latestTurn: undefined, updatedAt: minute * MINUTE });
}

test('two long-active idle sessions trading activity under 15 minutes apart never swap at the top', async () => {
  jest.setSystemTime(100 * MINUTE);
  const world = fixture([idleAt('a', 100), idleAt('b', 99)]);
  const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
  const orders: string[][] = [ids(result.current)];
  for (const [minute, id] of [[105, 'b'], [110, 'a'], [115, 'b'], [120, 'a'], [125, 'b'], [130, 'a'], [135, 'b']] as const) {
    jest.setSystemTime(minute * MINUTE);
    const rows = world.indexes[0].getRowItems(false) as HomeRow[];
    world.update(rows.map(item => item.session.id === id ? idleAt(id, minute) : item));
    await rerender({});
    orders.push(ids(result.current));
  }
  expect(new Set(orders.map(order => order.join()))).toEqual(new Set(['local:a,local:b']));
});

function whileAppActive() {
  const inactive = Object.getOwnPropertyDescriptor(AppState, 'currentState')!;
  Object.defineProperty(AppState, 'currentState', { value: 'active', configurable: true });
  const unbind = bindClock();
  return () => {
    unbind();
    Object.defineProperty(AppState, 'currentState', inactive);
    bindClock()();
  };
}

test('a session quiet for 15 minutes leaves the live group on the clock tick, with no list change', async () => {
  const restore = whileAppActive();
  try {
    jest.setSystemTime(100 * MINUTE);
    const world = fixture([idleAt('x', 100), idleAt('y', 0)]);
    const { result, rerender } = await renderHook(() => useHomeItems(world.indexes, 'priority', empty, '', {}, empty));
    jest.setSystemTime(110 * MINUTE);
    world.update([idleAt('x', 110), idleAt('y', 110)]);
    await rerender({});
    jest.setSystemTime(112 * MINUTE);
    world.update([idleAt('x', 112), idleAt('y', 110)]);
    await rerender({});
    expect(ids(result.current)).toEqual(['local:y', 'local:x']);
    await act(async () => { jest.advanceTimersByTime(12 * MINUTE + 59_000); });
    expect(ids(result.current)).toEqual(['local:y', 'local:x']);
    await act(async () => { jest.advanceTimersByTime(2_000); });
    expect(ids(result.current)).toEqual(['local:x', 'local:y']);
  } finally {
    restore();
  }
});
