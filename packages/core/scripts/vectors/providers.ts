import type { FolderInspection, UsageLimit } from "@minicode/protocol";
import { cliPathProblem, folderProblem } from "../../src/providerProblems";
import { compareSemver, parseOpenCodeVersion } from "../../src/openCodeVersion";
import { formatResetDuration, formatUsageLimitReset, usageLimitNotice } from "../../src/rateLimits";
import { adoptDeviceIdentity, deviceNameProblem, editDeviceIdentity, machineIdentityParams, machineNameProblem } from "../../src/machineIdentity";
import { HISTORY_PAGE, MACHINE_HISTORY, machineEventTitle, withMachineEvent, type MachineEvent } from "../../src/machineHistory";
import { defaultDeviceIcon, defaultMachineIcon, isMachineIcon, MACHINE_ICONS } from "../../src/machineIcons";
import { sameConnection } from "../../src/machineConnection";

const vectorFile = (cases: { input: unknown; output: unknown }[]) => `${JSON.stringify(cases, null, 2)}\n`;

const ZONE = "America/New_York";
const LOCALE = Intl.DateTimeFormat().resolvedOptions().locale;
const NOW = Date.parse("2026-11-05T15:00:00-05:00");
const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;

function inZone<T extends object>(cases: T[], run: (input: T) => unknown): string {
  const previous = process.env.TZ;
  process.env.TZ = ZONE;
  try {
    return vectorFile(cases.map((input) => ({ input: { zone: ZONE, locale: LOCALE, now: NOW, ...input }, output: run(input) })));
  } finally {
    if (previous === undefined) delete process.env.TZ;
    else process.env.TZ = previous;
  }
}

const DURATIONS = [0, -1, 59_999, 47 * MINUTE, 3 * HOUR + 54 * MINUTE, 2 * HOUR, 6 * DAY + 7 * HOUR, 3 * DAY];
const BINARIES: { provider: string; error?: string; version?: string }[] = [
  { provider: "claude", error: "spawn failed" },
  { provider: "claude", version: "garbage" },
  { provider: "codex", version: "codex-cli 0.98.1" },
  { provider: "codex", version: "codex-cli0.98.1" },
  { provider: "codex", version: "Codex 1.0.0" },
  { provider: "codex" },
  { provider: "opencode", version: "opencode 2.1.4" },
  { provider: "opencode", version: "1.18.31" },
  { provider: "opencode", version: "dev build" },
  { provider: "opencode", version: "v12.3.45-beta" },
];
const FOLDERS: { harness: string; inspection: FolderInspection }[] = [
  { harness: "claude", inspection: { path: "/x", found: ["settings.json"] } },
  { harness: "claude", inspection: { path: "/x", found: [], error: "not_found" } },
  { harness: "codex", inspection: { path: "/x/f", found: [], error: "not_a_directory" } },
  { harness: "pi", inspection: { path: "/y", found: [], error: "no_markers" } },
  { harness: "opencode", inspection: { path: "/z", found: [], error: "unknown" as never } },
];
const SEMVERS: [string, string][] = [["2.1.0", "2.0.9"], ["1.18.31", "2.0.0"], ["2.0", "2.0.0"], ["x.1", "0.1"], ["3", "2.9.9"]];

const HISTORY: MachineEvent[] = Array.from({ length: 50 }, (_, index) => ({ event: index % 2 ? "paired" : "disconnected", actor: "machine", at: 1000 - index }));
const EVENTS: MachineEvent[] = [
  { event: "paired", at: 1 },
  { event: "disconnected", at: 2 },
  { event: "disconnected", actor: "this", at: 3 },
  { event: "disconnected", actor: "machine", at: 4 },
  { event: "accessEnded", actor: "this", at: 5 },
];
const NAMES = ["Studio", "  Studio  ", "", "a\u0007b", "x".repeat(100), "x".repeat(101), "😀".repeat(64), "😀".repeat(65), "tab\there", "  spaced  "];
const CHANGES = [{ name: "  New  " }, { name: "   " }, { icon: "rocket" }, { name: "Box", icon: "" }, {}];
const DEVICE = { name: "Mac", icon: "laptop", updatedAt: 100 };
const DEVICE_EDITS = [{ name: " Mini " }, { icon: "phone" }, { name: "" }, { icon: "" }, { name: "x".repeat(65) }];
const REMOTES = [
  { name: " Studio ", icon: "cpu", updatedAt: 200 },
  { name: "Old", updatedAt: 100 },
  { name: "", updatedAt: 300 },
  { name: "Plain", icon: "", updatedAt: 300 },
  { name: "NoStamp" },
];


const LIMITS: UsageLimit[] = [
  {}, { resetsAt: NOW - 1 }, { resetsAt: NOW + 3 * HOUR },
  { accountBlock: "creditsExhausted" }, { accountBlock: "noSubscription" },
  { accountBlock: "accountRestricted", resetsAt: NOW + HOUR },
];

export const PROVIDER_VECTORS: Record<string, () => string> = {
  "providers/usage-limit": () => inZone([
    ...DURATIONS.map(ms => ({ ms })),
    ...[NOW + 2 * HOUR, NOW + 2 * DAY].map(resetsAt => ({ limitReset: { resetsAt, clock: "12h" as const } })),
    ...LIMITS.map(limit => ({ limit })),
  ], input => {
    if ("ms" in input) return formatResetDuration(input.ms);
    if ("limitReset" in input) return formatUsageLimitReset(input.limitReset.resetsAt, NOW, input.limitReset.clock, LOCALE);
    return usageLimitNotice(input.limit, NOW, "24h");
  }),
  "providers/cli-path-problem": () =>
    vectorFile([
      ...BINARIES.map(({ provider, ...inspection }) => ({ input: { provider, inspection }, output: cliPathProblem(provider as never, inspection) })),
      ...["opencode 2.1.4", "v1.2", "a1.2.3.4b", ""].map((output) => ({ input: { parse: output }, output: parseOpenCodeVersion(output) })),
      ...SEMVERS.map(([left, right]) => ({ input: { compare: [left, right] }, output: Math.sign(compareSemver(left, right)) })),
    ]),
  "providers/folder-problem": () =>
    vectorFile(FOLDERS.map((input) => ({ input, output: folderProblem(input.harness as never, input.inspection) }))),
  "machines/history": () =>
    vectorFile([
      { input: { history: HISTORY, event: EVENTS[2] }, output: { history: withMachineEvent(HISTORY, EVENTS[2]), limit: MACHINE_HISTORY, page: HISTORY_PAGE } },
      { input: { history: [], event: EVENTS[0] }, output: { history: withMachineEvent([], EVENTS[0]), limit: MACHINE_HISTORY, page: HISTORY_PAGE } },
      ...EVENTS.map((event) => ({ input: { title: event }, output: machineEventTitle(event, "Studio", "this iPhone") })),
    ]),
  "machines/identity": () =>
    vectorFile([
      ...NAMES.map((name) => ({ input: { name }, output: { machine: machineNameProblem(name) ?? null, device: deviceNameProblem(name) ?? null } })),
      ...CHANGES.map((change) => ({ input: { change }, output: machineIdentityParams(change) })),
      ...DEVICE_EDITS.map((change) => {
        try {
          return { input: { edit: change, current: DEVICE, now: 500 }, output: { ok: editDeviceIdentity(DEVICE, change, 500) } };
        } catch (error) {
          return { input: { edit: change, current: DEVICE, now: 500 }, output: { error: (error as Error).message } };
        }
      }),
      ...REMOTES.map((remote) => ({ input: { adopt: remote, current: DEVICE }, output: adoptDeviceIdentity(DEVICE, remote as never) ?? null })),
    ]),
  "machines/icons": () =>
    vectorFile([
      { input: { list: true }, output: [...MACHINE_ICONS] },
      ...(["ssh", "paired", "this"] as const).map((via) => ({ input: { via }, output: defaultMachineIcon(via) })),
      ...(["desktop", "mobile", "web", "unknown"] as const).map((kind) => ({ input: { kind }, output: defaultDeviceIcon(kind) ?? null })),
      ...["rocket", "Rocket", "", null, "unicorn"].map((id) => ({ input: { icon: id }, output: isMachineIcon(id) })),
    ]),
  "machines/same-connection": () => {
    const pool: unknown[] = [{ kind: "open" }, { kind: "open" }, "peer-open", 1000, null];
    const pairs: [number[], number[]][] = [[[0], [0]], [[0], [1]], [[0, 2, 3], [0, 2, 3]], [[0, 2], [0, 2, 3]], [[4], [4]], [[2, 3], [3, 2]]];
    return vectorFile(pairs.map(([a, b]) => ({ input: { pool, a, b }, output: sameConnection(a.map((index) => pool[index]), b.map((index) => pool[index])) })));
  },
};
