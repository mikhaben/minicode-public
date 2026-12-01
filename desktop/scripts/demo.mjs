import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { startMockServer } from "../parity/compare.mjs";
import { launchGroup } from "./process-group.mjs";

const here = dirname(fileURLToPath(import.meta.url));
export const REPOSITORY = resolve(here, "..", "..");

export const APPS = {
  minicode: { label: "Minicode", binary: "minicode-native", platforms: ["desktop", "ios"] },
  minibot: { label: "MiniBot", binary: "minibot-native", platforms: ["desktop", "ios", "android"] },
};
export const DEFAULT_CASE = { minicode: "agents", minibot: "populated" };
export const DESKTOP_HOSTS = ["darwin", "linux"];

export const CASES = {
  minicode: {
    agents: { about: "running agents, tool approvals, a question, failed and stopped turns, automations", desktop: ["--scenario", "agents"], phone: "agents" },
    demo: { about: "projects with idle sessions and an inbox, without the agent tree", desktop: ["--scenario", "demo"], phone: "demo" },
    visuals: { about: "a reply with charts, numbers and drawings", desktop: ["--scenario", "demo", "--fixture", "visuals"] },
    empty: { about: "a connected machine with no sessions", desktop: ["--scenario", "empty"], phone: "empty" },
  },
  minibot: {
    populated: { about: "sample machines and conversations", desktop: ["--minibot", "populated"], phone: "populated" },
    agents: { about: "the home chat with running sub-agents", desktop: ["--minibot", "agents"] },
    approval: { about: "a tool call waiting for Allow or Deny", desktop: ["--minibot", "approval"], phone: "agent-status-approval" },
    streaming: { about: "a reply that is still streaming", desktop: ["--minibot", "streaming"] },
    "agent-status-working": { about: "the agent working on a tool call", desktop: ["--minibot", "agent-status-working"], phone: "agent-status-working" },
    "agent-status-question": { about: "the agent waiting on a question", desktop: ["--minibot", "agent-status-question"], phone: "agent-status-question" },
    "agent-status-failed": { about: "a failed turn", desktop: ["--minibot", "agent-status-failed"], phone: "agent-status-failed" },
    "agent-status-done": { about: "a finished turn", desktop: ["--minibot", "agent-status-done"], phone: "agent-status-done" },
    "turn-error": { about: "a turn that ended with a provider error", desktop: ["--minibot", "turn-error"], phone: "turn-error" },
    visuals: { about: "a reply with numbers and charts", phone: "visuals" },
    "no-machines": { about: "first start with no paired machine", desktop: ["--minibot", "no-machines"], phone: "no-machines" },
  },
};

export class DemoUsageError extends Error {}

const caseKey = (platform) => (platform === "desktop" ? "desktop" : "phone");
const casesFor = (app, platform) => Object.keys(CASES[app]).filter((name) => CASES[app][name][caseKey(platform)] !== undefined);

export function usage() {
  return [
    "usage: pnpm demo [--app minicode|minibot] [--platform desktop|ios|android] [--case <name>] [--bin <desktop binary>] [--device <simulator udid|emulator serial>]",
    "       pnpm demo --list",
    "",
    "Opens an app on synthetic sample data. Defaults: --app minicode --platform desktop, case agents (Minicode) or populated (MiniBot).",
    "Desktop runs the release binary from desktop/target/release unless --bin names another; it gets a fresh temporary data root that is deleted on exit.",
    "Phones start an owned Metro for the installed debug build; --device opens the app on that booted simulator or emulator.",
    "Reset: quit and run again (phones: relaunch the app or reload JavaScript). Quit: Ctrl-C here, or close the desktop window.",
  ].join("\n");
}

export function listing() {
  const lines = [];
  for (const [app, { label, platforms }] of Object.entries(APPS)) {
    lines.push(`${label} (--app ${app}): ${platforms.join(", ")}; default case ${DEFAULT_CASE[app]}`);
    for (const [name, entry] of Object.entries(CASES[app])) {
      const on = platforms.filter((platform) => entry[caseKey(platform)] !== undefined);
      lines.push(`  ${name.padEnd(22)} ${on.join(", ").padEnd(22)} ${entry.about}`);
    }
  }
  return lines.join("\n");
}

export function parseDemoArgs(argv, host = process.platform) {
  let values;
  try {
    ({ values } = parseArgs({ args: argv, strict: true, allowPositionals: false, options: {
      app: { type: "string" }, platform: { type: "string" }, case: { type: "string" }, bin: { type: "string" }, device: { type: "string" },
      list: { type: "boolean" }, help: { type: "boolean", short: "h" },
    } }));
  } catch (error) {
    throw new DemoUsageError(`${error.message}\n${usage()}`);
  }
  if (values.help) return { help: true };
  if (values.list) return { list: true };
  const app = values.app ?? "minicode";
  if (!APPS[app]) throw new DemoUsageError(`unknown --app ${app}; choose ${Object.keys(APPS).join(" or ")}`);
  const { label, platforms } = APPS[app];
  const platform = values.platform ?? "desktop";
  if (!platforms.includes(platform)) throw new DemoUsageError(`${label} has no ${platform} app; its platforms: ${platforms.join(", ")}`);
  const name = values.case ?? DEFAULT_CASE[app];
  if (!CASES[app][name]) throw new DemoUsageError(`unknown ${label} case ${name}; run pnpm demo --list`);
  if (CASES[app][name][caseKey(platform)] === undefined) throw new DemoUsageError(`${label} case ${name} has no ${platform} version; ${platform} cases: ${casesFor(app, platform).join(", ")}`);
  if (platform === "desktop" && !DESKTOP_HOSTS.includes(host)) throw new DemoUsageError(`the desktop apps run on macOS and Linux, not ${host}`);
  if (platform === "ios" && host !== "darwin") throw new DemoUsageError(`the iOS Simulator needs macOS, not ${host}`);
  if (platform !== "desktop" && values.bin !== undefined) throw new DemoUsageError("--bin names a desktop binary; phones use their installed debug build");
  if (platform === "desktop" && values.device !== undefined) throw new DemoUsageError("--device applies only to --platform ios or android");
  if (values.bin === "" || values.device === "") throw new DemoUsageError("--bin and --device need a value");
  return { app, platform, case: name, ...(values.bin === undefined ? {} : { bin: resolve(values.bin) }), ...(values.device === undefined ? {} : { device: values.device }) };
}

const exitCode = (status) => status.code ?? 128 + ({ SIGINT: 2, SIGTERM: 15, SIGKILL: 9 }[status.signal] ?? 0);

function aborted(signal) {
  return new Promise((resolveAbort) => {
    if (signal.aborted) resolveAbort();
    else signal.addEventListener("abort", () => resolveAbort(), { once: true });
  });
}

async function settle(steps) {
  const problems = [];
  for (const step of steps) {
    try {
      await step();
    } catch (error) {
      problems.push(error);
    }
  }
  if (problems.length === 1) throw problems[0];
  if (problems.length > 1) throw new AggregateError(problems, problems.map((problem) => problem.message).join("; "));
}

export async function runDesktop(choice, { signal, startMock = startMockServer, launch = launchGroup, scratch = tmpdir(), log = console.log, output = "inherit" } = {}) {
  const { label, binary } = APPS[choice.app];
  const program = choice.bin ?? join(REPOSITORY, "desktop", "target", "release", binary);
  if (!existsSync(program)) throw new DemoUsageError(`no ${label} binary at ${program}; build it first: (cd desktop && cargo build --release --locked --bin ${binary}), or pass --bin`);
  const dataRoot = mkdtempSync(join(scratch, `minicode-demo-${choice.app}-`));
  let mock;
  let app;
  try {
    if (signal?.aborted) return 130;
    mock = await startMock(CASES[choice.app][choice.case].desktop, { signal });
    app = launch(program, ["--mock-url", mock.url, "--ticket", mock.ticket, "--data-root", dataRoot], { output });
    const started = new Promise((resolveStart, rejectStart) => {
      app.child.once("spawn", resolveStart);
      app.child.once("error", rejectStart);
    });
    await started;
    log(`${label} desktop demo is open: case ${choice.case}, synthetic data only, temporary data root ${dataRoot}.`);
    log("Reset: quit and run again. Quit: close the window or press Ctrl-C here.");
    const ended = await Promise.race([app.exited, ...(signal ? [aborted(signal).then(() => undefined)] : [])]);
    if (ended === undefined) return 130;
    if (ended.code !== 0) log(`${label} exited ${ended.code ?? ended.signal}`);
    return exitCode(ended);
  } finally {
    await settle([
      async () => { await app?.stop(); },
      async () => { await mock?.stop(); },
      async () => { rmSync(dataRoot, { recursive: true, force: true }); },
    ]);
  }
}

async function main(argv) {
  let choice;
  try {
    choice = parseDemoArgs(argv);
  } catch (error) {
    if (!(error instanceof DemoUsageError)) throw error;
    console.error(error.message);
    return 2;
  }
  if (choice.help) {
    console.log(usage());
    return 0;
  }
  if (choice.list) {
    console.log(listing());
    return 0;
  }
  const controller = new AbortController();
  for (const name of ["SIGINT", "SIGTERM", "SIGHUP"]) process.once(name, () => controller.abort());
  try {
    return await runDesktop(choice, { signal: controller.signal });
  } catch (error) {
    console.error(error.message);
    return error instanceof DemoUsageError ? 2 : 1;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  process.exitCode = await main(process.argv.slice(2));
}
