import { groupSessions, resolveProjectAppearance, sessionDisplayTitle, type HarnessId } from '@minicode/core';
import { hslToRgb, isHexColor } from '@minicode/theme';
import type { HostProject } from '@minicode/protocol';
import { homeRowStatus, type HomeRow } from '../data/sessionIndex';

/** The large Sessions widget shows 6 rows; the rest is room for a push to move a session up (widgets plan, Decisions). */
export const WIDGET_SESSION_LIMIT = 12;

export type WidgetStatus = 'needs' | 'failed' | 'finished' | 'working';
export type WidgetMascot = { color: string; rest: readonly string[]; talk: readonly string[] };
export type WidgetSession = { machine: string; id: string; title: string; status: WidgetStatus; detail?: string; project?: string; mascot?: WidgetMascot; updatedAt: number };
export type WidgetMachine = { id: string; name: string; offline: boolean };
export type WidgetSnapshot = { v: 1; writtenAt: number; working: string; paired: boolean; counts: Record<WidgetStatus, number>; sessions: WidgetSession[]; machines: WidgetMachine[] };

export type SnapshotMachine = {
  id: string; name: string; offline: boolean;
  rows: readonly HomeRow[]; projects: readonly HostProject[];
};
export type SnapshotInput = { now: number; working: string; machines: readonly SnapshotMachine[] };

const STATUS: Record<ReturnType<typeof homeRowStatus>, WidgetStatus | null> = {
  needs: 'needs', failed: 'failed', unseen: 'finished', working: 'working', sending: 'working', background: 'working', idle: null,
};

export function buildWidgetSnapshot({ now, working, machines }: SnapshotInput): WidgetSnapshot {
  const counts: Record<WidgetStatus, number> = { needs: 0, failed: 0, finished: 0, working: 0 };
  const online = machines.filter(machine => !machine.offline);
  const shown = online.length > 0 ? online : machines;
  const rows = shown.flatMap(machine => machine.rows);
  const projects = shown.flatMap(machine => machine.projects.map(project => ({ machine: machine.id, project })));
  const ordered = groupSessions([...rows], 'priority', projects, { pinned: false, status: homeRowStatus }).flatMap(group => group.rows);
  const sessions: WidgetSession[] = [];
  for (const row of ordered) {
    const status = STATUS[homeRowStatus(row)];
    if (!status) continue;
    counts[status]++;
    if (sessions.length < WIDGET_SESSION_LIMIT) sessions.push(widgetSession(row, status, projects.find(entry => entry.machine === row.machine && entry.project.id === row.session.projectId)?.project));
  }
  return {
    v: 1, writtenAt: now, working: hexColor(working), paired: machines.length > 0, counts, sessions,
    machines: machines.map(({ id, name, offline }) => ({ id, name, offline })),
  };
}

function widgetSession(row: HomeRow, status: WidgetStatus, project: HostProject | undefined): WidgetSession {
  const { session } = row;
  const appearance = resolveProjectAppearance(session.cwd, project);
  const detail = status === 'needs' ? session.attention?.title : status === 'failed' ? session.latestTurn?.error?.split('\n')[0] : undefined;
  return {
    machine: row.machine, id: session.id, title: sessionDisplayTitle(session.title, session.harness as HarnessId), status,
    ...(detail ? { detail } : {}),
    project: appearance.label,
    mascot: { color: hexColor(appearance.color), rest: appearance.mascot.rest, talk: appearance.mascot.talk },
    updatedAt: session.updatedAt,
  };
}

/** The theme's and projects' CSS colors (`#rrggbb` or the rgb, rgba and hsl functions) as `#rrggbb`, the one form the widgets parse. */
export function hexColor(css: string): string {
  if (isHexColor(css)) return css.toLowerCase();
  const numbers = (css.match(/-?\d+(\.\d+)?/g) ?? []).map(Number);
  const hex = (r: number, g: number, b: number) => `#${[r, g, b].map(value => Math.round(value).toString(16).padStart(2, '0')).join('')}`;
  if (/^rgba?\(/.test(css) && numbers.length >= 3) return hex(numbers[0]!, numbers[1]!, numbers[2]!);
  if (/^hsla?\(/.test(css) && numbers.length >= 3) { const { r, g, b } = hslToRgb(numbers[0]!, numbers[1]!, numbers[2]!); return hex(r, g, b); }
  throw new Error(`Widget snapshot: unsupported color ${css}`);
}
