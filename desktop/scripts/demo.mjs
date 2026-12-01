import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { startMockServer } from "../parity/compare.mjs";
import { launchGroup, runGroup } from "./process-group.mjs";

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
    approval: { about: "a tool call waiting for Allow or Deny", desktop: ["--minibot", "approval"] },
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

export const PHONES = {
  minicode: { package: "@minicode/minicode-mobile", dir: "mobile/minicode-mobile", port: 8081, config: "MINICODE", env: (name) => ({ EXPO_PUBLIC_MINICODE_SOURCE: "host-mock", EXPO_PUBLIC_MINICODE_CASE: name }) },
  minibot: { package: "@minicode/minibot-mobile", dir: "mobile/minibot-mobile", port: 8082, config: "MINIBOT", env: (name) => ({ EXPO_PUBLIC_MINIBOT_SOURCE: "host-mock", EXPO_PUBLIC_MINIBOT_CASE: name }) },
};
export const METRO_START_MS = 180_000;
export const ANDROID_DEBUG_PORT = 8081;
export const DEVICE_COMMAND_MS = 60_000;
const LOOPBACKS = ["127.0.0.1", "::1"];
const PROBE_MS = 1_000;
const POLL_MS = 250;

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

export function phoneIdentity(app, repository = REPOSITORY) {
  const dir = join(repository, PHONES[app].dir);
  const { expoBuildConfig } = createRequire(import.meta.url)(join(repository, "scripts", "expo-build-config.cjs"));
  const config = expoBuildConfig(JSON.parse(readFileSync(join(dir, "app.json"), "utf8")).expo, dir, PHONES[app].config);
  return { dir, ios: config.ios?.bundleIdentifier, android: config.android?.package };
}

export function portAnswers(port, host) {
  return new Promise((resolveProbe) => {
    const socket = connect({ port, host });
    const done = (answered) => { socket.destroy(); resolveProbe(answered); };
    socket.setTimeout(PROBE_MS, () => done(false));
    socket.once("connect", () => done(true));
    socket.once("error", () => done(false));
  });
}

export async function refuseBusyPort(port, probe = portAnswers) {
  for (const host of LOOPBACKS) {
    if (await probe(port, host)) throw new DemoUsageError(`port ${port} already answers on ${host}; the demo never reuses another Metro or moves to another port. Stop that process and run again.`);
  }
}

export async function waitForMetro({ metro, port, projectRoot, startMs = METRO_START_MS, output = () => "" }) {
  const expected = realpathSync(projectRoot);
  const deadline = Date.now() + startMs;
  let last = "no answer yet";
  while (Date.now() < deadline) {
    if (!metro.running()) throw new Error(`Metro exited before it was ready: ${output().trim().split("\n").slice(-3).join(" | ")}`);
    try {
      const response = await fetch(`http://localhost:${port}/status`, { signal: AbortSignal.timeout(PROBE_MS) });
      const body = await response.text();
      const header = response.headers.get("x-react-native-project-root");
      const root = header === null ? undefined : realpathSync(decodeURI(header));
      if (body === "packager-status:running" && root === expected) return;
      if (body === "packager-status:running") throw new Error(`port ${port} serves Metro for ${header ?? "an unnamed project"}, not ${expected}`);
      last = `status answered ${JSON.stringify(body.slice(0, 80))}`;
    } catch (error) {
      if (error.message.startsWith(`port ${port} serves`)) throw error;
      last = error.message;
    }
    await sleep(POLL_MS);
  }
  throw new Error(`Metro on port ${port} was not ready within METRO_START_MS=${startMs} (${last}): ${output().trim().split("\n").slice(-3).join(" | ")}`);
}

function deviceCommands(platform, device, id, port) {
  if (platform === "ios") return {
    check: [["xcrun", ["simctl", "get_app_container", device, id, "app"]]],
    open: [["xcrun", ["simctl", "launch", "--terminate-running-process", device, id, "-RCT_jsLocation", `localhost:${port}`]]],
    close: [["xcrun", ["simctl", "terminate", device, id]]],
  };
  return {
    check: [["adb", ["-s", device, "shell", "pm", "path", id]]],
    open: [["adb", ["-s", device, "reverse", `tcp:${ANDROID_DEBUG_PORT}`, `tcp:${port}`]], ["adb", ["-s", device, "shell", "am", "start", "-S", "-n", `${id}/.MainActivity`]]],
    close: [["adb", ["-s", device, "shell", "am", "force-stop", id]], ["adb", ["-s", device, "reverse", "--remove", `tcp:${ANDROID_DEBUG_PORT}`]]],
  };
}

const commandLine = ([program, args]) => [program, ...args].join(" ");

async function confirmDevice(platform, device, run) {
  if (platform === "ios") {
    const listed = await run("xcrun", ["simctl", "list", "devices", "booted", "--json"], { timeoutMs: DEVICE_COMMAND_MS });
    const booted = listed.code === 0 ? Object.values(JSON.parse(listed.stdout).devices).flat() : [];
    if (!booted.some((entry) => entry.udid === device)) throw new DemoUsageError(`--device ${device} is not a booted iOS Simulator; boot one and pass its UDID from \`xcrun simctl list devices booted\`. Physical iPhones are not opened by the demo.`);
    return;
  }
  if (!/^emulator-\d+$/.test(device)) throw new DemoUsageError(`--device ${device} is not an Android emulator serial (emulator-<port>); physical phones are not opened by the demo`);
  const listed = await run("adb", ["devices"], { timeoutMs: DEVICE_COMMAND_MS });
  if (!listed.stdout.split("\n").some((line) => line.trim() === `${device}\tdevice`)) throw new DemoUsageError(`--device ${device} is not an attached, ready emulator in \`adb devices\``);
}

async function runAll(commands, run) {
  for (const command of commands) {
    const result = await run(command[0], command[1], { timeoutMs: DEVICE_COMMAND_MS });
    if (result.code !== 0) throw new Error(`${commandLine(command)} exited ${result.code}: ${(result.stderr || result.stdout).trim().split("\n").slice(-2).join(" | ")}`);
  }
}

export async function runPhone(choice, { signal, launch = launchGroup, run = runGroup, probe = portAnswers, ready = waitForMetro, log = console.log, repository = REPOSITORY, port = PHONES[choice.app].port } = {}) {
  const { label } = APPS[choice.app];
  const phone = PHONES[choice.app];
  const identity = phoneIdentity(choice.app, repository);
  const id = identity[choice.platform];
  const expo = join(identity.dir, "node_modules", ".bin", "expo");
  if (!existsSync(expo)) throw new DemoUsageError(`no Expo CLI at ${expo}; run pnpm install --frozen-lockfile from the repository root first`);
  const build = `pnpm --filter ${phone.package} exec expo run:${choice.platform} --no-bundler${choice.platform === "ios" ? " --device <simulator name or udid>" : " --device <emulator>"}`;
  const commands = choice.device === undefined ? undefined : deviceCommands(choice.platform, choice.device, id, port);
  if (commands) {
    await confirmDevice(choice.platform, choice.device, run);
    const installed = await run(commands.check[0][0], commands.check[0][1], { timeoutMs: DEVICE_COMMAND_MS });
    if (installed.code !== 0 || (choice.platform === "android" && !installed.stdout.startsWith("package:"))) throw new DemoUsageError(`${label}'s debug app ${id} is not installed on ${choice.device}; build and install it once: ${build}`);
  }
  await refuseBusyPort(port, probe);
  if (signal?.aborted) return 130;
  let output = "";
  const metro = launch(expo, ["start", "--localhost", "--port", String(port)], {
    cwd: identity.dir,
    env: { ...process.env, EXPO_OFFLINE: "1", EXPO_NO_TELEMETRY: "1", ...phone.env(CASES[choice.app][choice.case].phone) },
  });
  metro.child.stdout?.on("data", (chunk) => { output += chunk; });
  metro.child.stderr?.on("data", (chunk) => { output += chunk; });
  let opened = false;
  try {
    await Promise.race([ready({ metro, port, projectRoot: identity.dir, output: () => output }), ...(signal ? [aborted(signal).then(() => { throw new DemoUsageError("stopped before Metro was ready"); })] : [])]);
    if (commands) {
      opened = true;
      await runAll(commands.open, run);
    }
    log(`${label} ${choice.platform} sample data, case ${choice.case}: Metro serves it on http://localhost:${port} for ${identity.dir}.`);
    if (commands) log(`Opened ${id} on ${choice.device}. Reset: relaunch the app or reload JavaScript. Quit: Ctrl-C here.`);
    else log(`Open it on a simulator or emulator where the debug app is installed (build once: ${build}):\n  ${deviceCommands(choice.platform, "<device>", id, port).open.map(commandLine).join("\n  ")}\nor run again with --device <device>. Reset: relaunch the app or reload JavaScript. Quit: Ctrl-C here.`);
    const ended = await Promise.race([metro.exited, ...(signal ? [aborted(signal).then(() => undefined)] : [])]);
    if (ended === undefined) return 130;
    log(`Metro exited ${ended.code ?? ended.signal}: ${output.trim().split("\n").slice(-3).join(" | ")}`);
    return 1;
  } finally {
    await settle([
      async () => { if (opened) await runAll(commands.close, run); },
      async () => { await metro.stop(); },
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
    return await (choice.platform === "desktop" ? runDesktop : runPhone)(choice, { signal: controller.signal });
  } catch (error) {
    if (controller.signal.aborted) return 130;
    console.error(error.message);
    return error instanceof DemoUsageError ? 2 : 1;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  process.exitCode = await main(process.argv.slice(2));
}
