import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { HostSessionSummary } from '@minicode/protocol';
import type { HomeRow } from '../data/sessionIndex';
import { buildWidgetSnapshot, hexColor, WIDGET_SESSION_LIMIT, type SnapshotMachine } from './snapshot';

const NOW = Date.UTC(2026, 10, 3, 9, 41);
const MIN = 60_000;
const FIXTURE = join(__dirname, '__fixtures__', 'snapshot.json');

type Kind = 'idle' | 'unseen' | 'needs' | 'failed' | 'working';
function row(id: string, kind: Kind, minutesAgo: number, extra: Partial<HostSessionSummary> = {}): HomeRow {
  const updatedAt = NOW - minutesAgo * MIN;
  const turn = kind === 'failed' ? { state: 'failed', error: 'linuxdeploy is missing\nexit 1' } : { state: 'settled' };
  const session = {
    id, title: `Session ${id}`, projectId: 'p1', cwd: '/Users/dev/minicode-backend', harness: 'claude', model: 'opus', revision: 1, runtimeMode: 'default', createdAt: updatedAt - 10 * MIN, updatedAt,
    status: kind === 'working' ? 'running' : 'idle',
    seenAt: kind === 'idle' ? updatedAt + 1 : updatedAt - 1,
    latestTurn: turn,
    ...(kind === 'needs' ? { needsInput: true, attention: { kind: 'approval', title: 'Bash: pnpm db:rotate --env staging' } } : {}),
    ...extra,
  } as unknown as HostSessionSummary;
  return { kind: 'row', key: id, machine: 'mac', session, fresh: false };
}


function machine(rows: HomeRow[], extra: Partial<SnapshotMachine> = {}): SnapshotMachine {
  return { id: 'mac', name: 'MacBook Pro', offline: false, rows, projects: [], ...extra };
}

/** Mock 27's order: needs you newest first, then failed, finished, working; idle never shows. */
function caseA() {
  return buildWidgetSnapshot({ now: NOW, working: '#459BF7', machines: [machine(
    [row('idle', 'idle', 1), row('unseen', 'unseen', 8), row('needs-old', 'needs', 20), row('failed', 'failed', 21), row('working', 'working', 3), row('needs-new', 'needs', 2)],
  )] });
}

// Source: mock 27 and the plan's "Session scope and order". Defects: idle rows counted or shown,
// a status out of the app's priority order, or needs-you sorted oldest first.
test('sessions follow the app priority order and counts skip idle', () => {
  const snapshot = caseA();
  expect(snapshot.sessions.map(session => [session.id, session.status])).toEqual([
    ['needs-new', 'needs'], ['needs-old', 'needs'], ['failed', 'failed'], ['unseen', 'finished'], ['working', 'working'],
  ]);
  expect(snapshot.counts).toEqual({ needs: 2, failed: 1, finished: 1, working: 1 });
  expect(snapshot.sessions[0]!.detail).toBe('Bash: pnpm db:rotate --env staging');
  expect(snapshot.sessions[2]!.detail).toBe('linuxdeploy is missing');
  expect(snapshot.sessions[0]!.mascot?.rest).toHaveLength(8);
});

// Defect: counts computed from the capped list, so the blocks undercount a busy machine.
test('the session list caps at its limit while counts cover every row', () => {
  const rows = Array.from({ length: 15 }, (_, i) => row(`w${i}`, 'working', i));
  const snapshot = buildWidgetSnapshot({ now: NOW, working: '#459BF7', machines: [machine(rows)] });
  expect(snapshot.sessions).toHaveLength(WIDGET_SESSION_LIMIT);
  expect(snapshot.counts.working).toBe(15);
});

// Defect: an unreachable machine's stale rows mixed into a reachable one's live blocks, as Home never does.
test("beside a reachable machine, an offline one keeps its name but none of its sessions", () => {
  const offline = machine([row('needs', 'needs', 2)], { id: 'vm', name: 'build-vm', offline: true });
  const snapshot = buildWidgetSnapshot({ now: NOW, working: '#459BF7', machines: [machine([row('working', 'working', 1)]), offline] });
  expect(snapshot.sessions.map(session => session.id)).toEqual(['working']);
  expect(snapshot.counts).toEqual({ needs: 0, failed: 0, finished: 0, working: 1 });
  expect(snapshot.machines[1]).toEqual({ id: 'vm', name: 'build-vm', offline: true });
});

// Source: owner, mock 27 Offline › Top row, All offline: the last known blocks stay, drawn grey. Defect: every machine offline empties the widget.
test("with every machine offline, the last known sessions stay", () => {
  const snapshot = buildWidgetSnapshot({ now: NOW, working: '#459BF7', machines: [machine([row('needs', 'needs', 2), row('failed', 'failed', 1)], { offline: true })] });
  expect(snapshot.sessions.map(session => session.id)).toEqual(['needs', 'failed']);
  expect(snapshot.counts).toEqual({ needs: 1, failed: 1, finished: 0, working: 0 });
});


// Defect: a color form the widgets cannot parse reaching the snapshot.
test.each([['#459BF7', '#459bf7'], ['rgb(69, 155, 247)', '#459bf7'], ['rgba(69, 155, 247, 0.5)', '#459bf7'], ['hsl(211 92% 62%)', '#459bf7']])('%s is written as %s', (css, hex) => {
  expect(hexColor(css)).toBe(hex);
});

test('no machines reads as not paired', () => {
  expect(buildWidgetSnapshot({ now: NOW, working: '#459BF7', machines: [] })).toMatchObject({ paired: false, sessions: [], machines: [] });
});

// The Swift contract check decodes this committed fixture. Defect: the builder's shape drifting
// from what Snapshot.swift decodes while both sides' own tests stay green.
test('the committed fixture is what the builder writes', () => {
  const written = `${JSON.stringify(caseA(), null, 2)}\n`;
  if (process.env.UPDATE_WIDGET_FIXTURE === '1') writeFileSync(FIXTURE, written);
  expect(readFileSync(FIXTURE, 'utf8')).toBe(written);
});
