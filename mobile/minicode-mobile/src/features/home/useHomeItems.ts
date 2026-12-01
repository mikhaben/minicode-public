import { useMemo, useState, useSyncExternalStore } from 'react';
import { orderSessionsByPriority, sessionPlaces, SESSION_STATUS_PRIORITY, STREAK_GAP_MS, type SessionPlaces, type SessionRowStatus } from '@minicode/core';
import { feedItems } from '../../data/homeFeed';
import { homeRowStatus, type FeedScope, type HomeOrder, type HomeRow, type HomeView, type SessionIndex } from '../../data/sessionIndex';
import { sendWorking } from '../../chat/sendWorking';
import { subscribeSeconds } from '../../motion/clock';
import { useHeldMap } from '../../motion/useHeldMap';


type Statuses = ReadonlyMap<string, SessionRowStatus>;
const NO_SENDS: ReadonlyMap<string, number> = new Map();

function subscribeTicks(listener: () => void) { return subscribeSeconds(() => listener()); }

function liveStreaks(places: SessionPlaces, now: number): number {
  let live = 0;
  for (const place of places.values()) if (now - place.streak.last < STREAK_GAP_MS) live++;
  return live;
}

/**
 * Hold only placement, across every machine before search/scope/collapse, never the rows themselves.
 * `sending` (`useSendingSessions`) makes a session this phone is sending a message read as sending
 * from the tap, before the machine's own `sending` says so (plan D6).
 */
export function useHomeItems(indexes: readonly SessionIndex[], view: HomeView, collapsed: ReadonlySet<string>, query: string, scope: FeedScope, include: ReadonlySet<string>, paused = false, sending = NO_SENDS, groupAcrossMachines = true) {
  const rows = indexes.flatMap(index => index.getRowItems(false)).map(row => ({
    id: row.key, pinned: row.session.pinned, updatedAt: row.session.updatedAt, row,
  }));
  const statusOf = (row: HomeRow): SessionRowStatus => {
    const own = homeRowStatus(row);
    return own !== 'needs' && own !== 'working' && sendWorking(sending, row.machine, row.session.id, row.session.revision) ? 'sending' : own;
  };
  const live: Statuses = new Map(rows.map(({ row }) => [row.key, statusOf(row)]));
  // Reduced Motion disables animation, not the hold that protects a row's touch target.
  const held = useHeldMap(live, paused);
  const [places, setPlaces] = useState<SessionPlaces>(() => new Map());
  const status = (id: string) => held.get(id) ?? live.get(id)!;
  const priority = (row: (typeof rows)[number]) => SESSION_STATUS_PRIORITY[status(row.id)];
  useSyncExternalStore(subscribeTicks, () => liveStreaks(places, Date.now()));
  const ordered = orderSessionsByPriority(rows, priority, places);
  if (rows.some(row => {
    const place = places.get(row.id);
    return place?.priority !== priority(row) || row.updatedAt > place.streak.last;
  })) {
    setPlaces(sessionPlaces(ordered, priority, places));
  }
  const positions = JSON.stringify(ordered.map(row => [row.id, status(row.id)]));
  const order = useMemo<HomeOrder>(() => {
    const placed: [string, SessionRowStatus][] = JSON.parse(positions);
    const byKey = new Map(placed.map(([id, status], index) => [id, { status, index }]));
    return {
      status: row => byKey.get(row.key)?.status ?? homeRowStatus(row),
      compare: (a, b) => byKey.get(a.key)!.index - byKey.get(b.key)!.index,
    };
  }, [positions]);
  const items = feedItems(indexes, view, collapsed, query, scope, include, order, groupAcrossMachines);
  const sendingRows = JSON.stringify(items.filter(item => item.kind === 'row' && live.get(item.key) === 'sending' && homeRowStatus(item) !== 'sending').map(item => item.key));
  return useMemo(() => {
    const keys = new Set<string>(JSON.parse(sendingRows));
    return items.map(item => item.kind === 'row' && keys.has(item.key) ? { ...item, status: 'sending' as const } : item);
  }, [items, sendingRows]);
}
