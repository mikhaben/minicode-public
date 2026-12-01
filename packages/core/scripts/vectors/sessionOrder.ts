import { orderSessionsByPriority, sessionPlaces, type SessionPlaces } from "../../src/sessionList";

const MINUTE = 60_000;

type OrderStep = { now: number; entries: { id: string; pinned?: boolean; updatedAt: number; priority: number }[] };

function idleSteps(times: number[], updatedAt: Record<string, (now: number) => number>): OrderStep[] {
  return times.map((minute) => ({
    now: minute * MINUTE,
    entries: Object.entries(updatedAt).map(([id, at]) => ({ id, updatedAt: at(minute) * MINUTE, priority: 3 })),
  }));
}

const lastAt = (...minutes: number[]) => (now: number) => Math.max(...minutes.filter((minute) => minute <= now));

const ownersLongStreak = idleSteps(
  [...Array.from({ length: 12 }, (_, step) => 880 + step * 10), 995, 1000],
  {
    "long-streak": (now) => Math.min(now, 995),
    "last-52m": lastAt(630, 948),
    "last-70m": lastAt(640, 930),
    "last-77m": lastAt(650, 923),
    "last-11h43m": lastAt(297),
  },
);

const twoRotating = idleSteps([100, 102, 104, 106], {
  a: lastAt(100, 104),
  b: lastAt(99, 102, 106),
  older: lastAt(40),
});

const quietRowLeavesTheLiveGroup = idleSteps([100, 110, 120, 124, 125], {
  x: (now) => now,
  y: lastAt(0, 110),
  z: lastAt(20),
});

const ORDER_INPUTS: { steps: OrderStep[] }[] = [
  {
    steps: [
      { now: 10, entries: [{ id: "other", updatedAt: 2, priority: 2 }, { id: "sent", updatedAt: 1, priority: 2 }] },
      { now: 11, entries: [{ id: "other", updatedAt: 2, priority: 2 }, { id: "sent", updatedAt: 5, priority: 2 }] },
      { now: 12, entries: [{ id: "other", updatedAt: 9, priority: 2 }, { id: "sent", updatedAt: 5, priority: 2 }] },
    ],
  },
  {
    steps: [
      { now: 0, entries: [{ id: "a", updatedAt: 3, priority: 2 }, { id: "b", updatedAt: 2, priority: 2 }, { id: "c", updatedAt: 1, priority: 2 }] },
      { now: 1000, entries: [{ id: "a", updatedAt: 3, priority: 1 }, { id: "b", updatedAt: 2, priority: 2 }, { id: "c", updatedAt: 1, priority: 2 }] },
      { now: 21000, entries: [{ id: "a", updatedAt: 4, priority: 2 }, { id: "b", updatedAt: 2, priority: 2 }, { id: "c", updatedAt: 1, priority: 2 }] },
      { now: 22000, entries: [{ id: "a", updatedAt: 4, priority: 1 }, { id: "b", updatedAt: 2, priority: 2 }, { id: "c", updatedAt: 1, priority: 2 }] },
      { now: 60000, entries: [{ id: "a", updatedAt: 5, priority: 2 }, { id: "b", updatedAt: 2, priority: 2 }, { id: "c", updatedAt: 1, priority: 2 }] },
    ],
  },
  {
    steps: [
      { now: 0, entries: [{ id: "old", updatedAt: 1, priority: 0 }, { id: "idle-new", updatedAt: 9, priority: 3 }, { id: "idle-old", updatedAt: 2, priority: 3 }] },
      {
        now: 5,
        entries: [
          { id: "old", updatedAt: 1, priority: 0 },
          { id: "new", updatedAt: 0, priority: 0 },
          { id: "idle-new", updatedAt: 9, priority: 3 },
          { id: "idle-old", updatedAt: 20, priority: 3 },
          { id: "pin", pinned: true, updatedAt: 0, priority: 3 },
        ],
      },
    ],
  },
  {
    steps: [
      {
        now: 0,
        entries: ["b", "a1", "a-1", "a-10", "a", "B", "A", "a0", "ab", "aB", "Ab", "session-rich", "session2", "session-10"]
          .map((id) => ({ id, updatedAt: 1, priority: 3 })),
      },
      {
        now: 0,
        entries: ["b", "a1", "a-1", "a-10", "a", "B", "A", "a0"].map((id) => ({ id, updatedAt: 1, priority: 2 })),
      },
    ],
  },
  {
    steps: [
      { now: 100 * MINUTE, entries: [{ id: "a", updatedAt: 1 * MINUTE, priority: 3 }, { id: "b", updatedAt: 2 * MINUTE, priority: 3 }, { id: "c", updatedAt: 50 * MINUTE, priority: 3 }] },
      { now: 101 * MINUTE, entries: [{ id: "a", updatedAt: 101 * MINUTE, priority: 2 }, { id: "b", updatedAt: 2 * MINUTE, priority: 3 }, { id: "c", updatedAt: 50 * MINUTE, priority: 3 }] },
      { now: 103 * MINUTE, entries: [{ id: "a", updatedAt: 103 * MINUTE, priority: 3 }, { id: "b", updatedAt: 102 * MINUTE, priority: 2 }, { id: "c", updatedAt: 50 * MINUTE, priority: 3 }] },
      { now: 106 * MINUTE, entries: [{ id: "a", updatedAt: 103 * MINUTE, priority: 3 }, { id: "b", updatedAt: 106 * MINUTE, priority: 3 }, { id: "c", updatedAt: 50 * MINUTE, priority: 3 }] },
      { now: 109 * MINUTE, entries: [{ id: "a", updatedAt: 109 * MINUTE, priority: 3 }, { id: "b", updatedAt: 106 * MINUTE, priority: 3 }, { id: "c", updatedAt: 50 * MINUTE, priority: 3 }] },
      { now: 130 * MINUTE, entries: [{ id: "a", updatedAt: 130 * MINUTE, priority: 3 }, { id: "b", updatedAt: 106 * MINUTE, priority: 3 }, { id: "c", updatedAt: 50 * MINUTE, priority: 3 }] },
    ],
  },
  { steps: ownersLongStreak },
  { steps: twoRotating },
  { steps: quietRowLeavesTheLiveGroup },
];

function runOrder(steps: OrderStep[]) {
  let places: SessionPlaces = new Map();
  return steps.map(({ now, entries }) => {
    const priority = (entry: OrderStep["entries"][number]) => entry.priority;
    const ordered = orderSessionsByPriority(entries, priority, places, undefined, now);
    places = sessionPlaces(ordered, priority, places, undefined, now);
    return {
      ordered: ordered.map((entry) => entry.id),
      places: Object.fromEntries([...places].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))),
    };
  });
}

export const SESSION_ORDER_VECTORS: Record<string, () => string> = {
  "session-list/order": () =>
    `${JSON.stringify(ORDER_INPUTS.map((input) => ({ input, output: runOrder(input.steps) })), null, 2)}\n`,
};
