import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { createServer as createHttpServer } from "node:http";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

import { startMockServer } from "../parity/compare.mjs";
import { CASES, DemoUsageError, listing, parseDemoArgs, phoneIdentity, refuseBusyPort, runDesktop, runPhone, waitForMetro } from "./demo.mjs";
import { groupAlive, launchGroup } from "./process-group.mjs";

const scratch = realpathSync(mkdtempSync(join(tmpdir(), "native-demo-test-")));
after(() => rmSync(scratch, { recursive: true, force: true }));
const GONE_MS = 10_000;

function script(name, body) {
  const path = join(scratch, name);
  writeFileSync(path, `#!${process.execPath}\n${body}`);
  chmodSync(path, 0o755);
  return path;
}
const FAKE_APP = script("fake-app.mjs", `
import { appendFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const args = process.argv.slice(2);
const root = args[args.indexOf("--data-root") + 1];
writeFileSync(join(root, "written-by-app"), "synthetic");
appendFileSync(process.env.DEMO_TEST_RECORD, JSON.stringify({ args, pid: process.pid, pgid: process.pid }) + "\\n");
if (process.env.DEMO_TEST_APP === "wait") setInterval(() => {}, 1000); else process.exit(Number(process.env.DEMO_TEST_APP ?? 0));
`);
const FAILING_MOCK = script("failing-mock.mjs", `
console.error("synthetic mock refused");
process.exit(1);
`);
const FAKE_MOCK = script("fake-mock.mjs", `
console.log("mock-server url=ws://127.0.0.1:9/ws-public ticket=00ff");
setInterval(() => {}, 1000);
`);
const FAKE_METRO = script("fake-metro.mjs", `
import { createServer } from "node:http";
const server = createServer((request, response) => {
  response.setHeader("X-React-Native-Project-Root", encodeURI(process.env.DEMO_TEST_ROOT));
  response.end(request.url === "/status" ? "packager-status:running" : "");
});
server.listen(Number(process.env.DEMO_TEST_PORT), "127.0.0.1", () => console.log("Waiting on http://localhost:" + process.env.DEMO_TEST_PORT));
if (process.env.DEMO_TEST_METRO_EXIT) setTimeout(() => process.exit(3), Number(process.env.DEMO_TEST_METRO_EXIT));
`);

async function gone(group, what) {
  const deadline = Date.now() + GONE_MS;
  while (groupAlive(group)) {
    if (Date.now() >= deadline) {
      try { process.kill(-group, "SIGKILL"); } catch {}
      assert.fail(`${what}: process group ${group} still runs ${GONE_MS} ms later`);
    }
    await sleep(20);
  }
}
const records = (file) => (existsSync(file) ? readFileSync(file, "utf8").trim().split("\n").filter(Boolean).map((line) => JSON.parse(line)) : []);
const refuse = (what) => () => { throw new Error(`${what} must not run`); };

function desktopRun(env, extra = {}, mockProgram = FAKE_MOCK) {
  const record = join(mkdtempSync(join(scratch, "record-")), "app.jsonl");
  const groups = { mock: undefined, app: undefined };
  const roots = mkdtempSync(join(scratch, "roots-"));
  const deps = {
    scratch: roots, log() {}, output: "ignore",
    startMock: (args, options) => startMockServer(args, { ...options, command: { program: mockProgram, args, cwd: scratch } }).then((mock) => { groups.mock = mock.group; return mock; }),
    launch: (program, args, options) => {
      const launched = launchGroup(program, args, { ...options, env: { ...process.env, DEMO_TEST_RECORD: record, ...env } });
      groups.app = launched.group;
      return launched;
    },
    ...extra,
  };
  return { record, groups, roots, deps };
}

test("arguments default to Minicode's desktop agents case and refuse what the apps do not have before anything starts", () => {
  assert.deepEqual(parseDemoArgs([], "darwin"), { app: "minicode", platform: "desktop", case: "agents" });
  assert.deepEqual(parseDemoArgs(["--app", "minibot"], "linux"), { app: "minibot", platform: "desktop", case: "home" });
  assert.deepEqual(parseDemoArgs(["--app", "minibot", "--platform", "android", "--case", "turn-error", "--device", "emulator-5554"], "darwin"), { app: "minibot", platform: "android", case: "turn-error", device: "emulator-5554" });
  const refused = [
    [["--app", "other"], /unknown --app other/],
    [["--platform", "android"], /Minicode has no android app; its platforms: desktop, ios/],
    [["--case", "streaming"], /unknown Minicode case streaming/],
    [["--app", "minibot", "--platform", "ios", "--case", "streaming"], /MiniBot case streaming has no ios version; ios cases: home, populated, agent-status-working/],
    [["--case", "visuals", "--platform", "ios"], /Minicode case visuals has no ios version/],
    [["--platform", "ios", "--bin", "/tmp/x"], /--bin names a desktop binary/],
    [["--device", "x"], /--device applies only to --platform ios or android/],
    [["--sessions", "3"], /Unknown option '--sessions'/],
    [["extra"], /Unexpected argument 'extra'/],
  ];
  for (const [argv, message] of refused) assert.throws(() => parseDemoArgs(argv, "darwin"), (error) => error instanceof DemoUsageError && message.test(error.message), argv.join(" "));
  assert.throws(() => parseDemoArgs([], "win32"), /the desktop apps run on macOS and Linux, not win32/);
  assert.throws(() => parseDemoArgs(["--platform", "ios"], "linux"), /the iOS Simulator needs macOS/);
});

const source = (path) => readFileSync(join(import.meta.dirname, "../..", path), "utf8");
function constList(text, name) {
  const block = text.match(new RegExp(`export const ${name} = \\[([\\s\\S]*?)\\] as const;`));
  assert.ok(block, `no ${name} list`);
  return [...block[1].matchAll(/["']([\w-]+)["']/g)].map((match) => match[1]);
}

test("every listed case selects a state its fixture source defines for each platform it claims", () => {
  for (const [app, cases] of Object.entries(CASES)) {
    for (const [name, entry] of Object.entries(cases)) {
      assert.ok(entry.desktop !== undefined || entry.phone !== undefined, `${app} ${name} has no platform`);
      if (entry.desktop) assert.equal(entry.desktop[0], app === "minicode" ? "--scenario" : "--minibot");
    }
  }
  const previews = constList(source("packages/minibot/src/fixtures.ts"), "PREVIEW_SCENARIOS");
  const world = source("packages/minibot/src/mockWorld.ts");
  const worldStates = [...previews, ...constList(world, "MOCK_WORLD_STATES")];
  const overlays = { "agent-status": constList(source("desktop/mock-server/src/minibot-overlays/agentStatus.ts"), "AGENT_STATUS_STATES") };
  assert.deepEqual(Object.keys(overlays).filter((family) => !constList(world, "MOCK_WORLD_OVERLAY_FAMILIES").includes(family)), []);
  const phoneStates = [...previews, ...constList(source("mobile/minibot-mobile/src/app/source.synthetic.ts"), "MOBILE_SYNTHETIC_CASES")];
  for (const [name, { desktop, phone }] of Object.entries(CASES.minibot)) {
    if (desktop) {
      const [, state, ...fixture] = desktop;
      const family = Object.keys(overlays).find((prefix) => state.startsWith(`${prefix}-`));
      assert.ok(family ? overlays[family].includes(state.slice(family.length + 1)) : worldStates.includes(state), `MiniBot desktop case ${name} -> ${state}`);
      if (fixture.length) assert.deepEqual(fixture, ["--fixture", "onboarded"], `MiniBot desktop case ${name}`);
    }
    if (phone) assert.ok(phoneStates.includes(phone), `MiniBot phone case ${name} -> ${phone}`);
  }
  const scenarios = readFileSync(join(import.meta.dirname, "../../packages/host/src/mock/scenario.ts"), "utf8");
  for (const [name, entry] of Object.entries(CASES.minicode)) {
    for (const value of [entry.desktop?.[1], entry.phone].filter(Boolean)) assert.match(scenarios, new RegExp(`"${value}"`), `Minicode case ${name} -> ${value}`);
  }
  assert.match(listing(), /no-machines\s+desktop, ios, android\s+first start/);
});

test("the desktop app gets the mock's URL and ticket and a fresh root it writes in; both process groups end and the root goes with the app", async () => {
  const first = desktopRun({ DEMO_TEST_APP: "0" });
  assert.equal(await runDesktop({ app: "minicode", case: "agents", bin: FAKE_APP }, first.deps), 0);
  const second = desktopRun({ DEMO_TEST_APP: "0" });
  assert.equal(await runDesktop({ app: "minibot", case: "populated", bin: FAKE_APP }, second.deps), 0);
  const [one] = records(first.record), [two] = records(second.record);
  const root = (entry) => entry.args[entry.args.indexOf("--data-root") + 1];
  assert.deepEqual(one.args.slice(0, 4), ["--mock-url", "ws://127.0.0.1:9/ws-public", "--ticket", "00ff"]);
  assert.ok(root(one).startsWith(join(first.roots, "minicode-demo-minicode-")), root(one));
  assert.ok(root(two).startsWith(join(second.roots, "minicode-demo-minibot-")), root(two));
  assert.notEqual(root(one), root(two));
  for (const entry of [one, two]) assert.equal(existsSync(root(entry)), false, `${root(entry)} survived`);
  for (const run of [first, second]) {
    await gone(run.groups.mock, "mock");
    await gone(run.groups.app, "app");
  }
});

test("Ctrl-C stops the running app and the mock and deletes the root", async () => {
  const run = desktopRun({ DEMO_TEST_APP: "wait" });
  const controller = new AbortController();
  const result = runDesktop({ app: "minicode", case: "agents", bin: FAKE_APP }, { ...run.deps, signal: controller.signal });
  const deadline = Date.now() + GONE_MS;
  while (!records(run.record).length) { assert.ok(Date.now() < deadline, "the app never started"); await sleep(20); }
  const [entry] = records(run.record);
  const root = entry.args[entry.args.indexOf("--data-root") + 1];
  assert.equal(readFileSync(join(root, "written-by-app"), "utf8"), "synthetic");
  controller.abort();
  assert.equal(await result, 130);
  assert.equal(existsSync(root), false);
  await gone(run.groups.app, "app");
  await gone(run.groups.mock, "mock");
});

test("a mock that fails to start leaves no root and never opens the app; an app that cannot start still stops the mock", async () => {
  const failing = desktopRun({}, {}, FAILING_MOCK);
  await assert.rejects(runDesktop({ app: "minicode", case: "agents", bin: FAKE_APP }, { ...failing.deps, launch: refuse("the app") }), /exited 1 before printing its url: synthetic mock refused/);
  assert.deepEqual(records(failing.record), []);
  const broken = desktopRun({});
  const unrunnable = join(scratch, "not-executable");
  writeFileSync(unrunnable, "");
  assert.equal(await runDesktop({ app: "minibot", case: "populated", bin: unrunnable }, broken.deps), 127);
  await gone(broken.groups.mock, "mock");
  assert.deepEqual(readdirSync(broken.roots), []);
  await assert.rejects(runDesktop({ app: "minicode", case: "agents", bin: join(scratch, "missing") }, { startMock: refuse("the mock"), launch: refuse("the app"), log() {} }), (error) => error instanceof DemoUsageError && /no Minicode binary at .*missing; build it first/.test(error.message));
});

async function freePort() {
  const server = createServer();
  await new Promise((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
  const { port } = server.address();
  await new Promise((resolveClose) => server.close(resolveClose));
  return port;
}

test("a port answering on IPv4 or IPv6 loopback is refused, never reused or moved", async () => {
  for (const host of ["127.0.0.1", "::1"]) {
    const server = createServer();
    const listening = await new Promise((resolveListen) => { server.once("error", () => resolveListen(false)); server.listen(0, host, () => resolveListen(true)); });
    if (!listening) continue;
    const { port } = server.address();
    await assert.rejects(refuseBusyPort(port), new RegExp(`port ${port} already answers on ${host.replace(".", "\\.")}`));
    await new Promise((resolveClose) => server.close(resolveClose));
  }
  await refuseBusyPort(await freePort());
});

test("Metro is ready only when its own process serves the expected project root", async () => {
  const port = await freePort();
  const other = mkdtempSync(join(scratch, "other-project-"));
  const server = createHttpServer((request, response) => { response.setHeader("X-React-Native-Project-Root", encodeURI(other)); response.end("packager-status:running"); });
  await new Promise((resolveListen) => server.listen(port, "127.0.0.1", resolveListen));
  try {
    await assert.rejects(waitForMetro({ metro: { running: () => true }, port, projectRoot: scratch, startMs: 5_000 }), /serves Metro for .*other-project-.*, not /);
    await assert.rejects(waitForMetro({ metro: { running: () => false }, port, projectRoot: other }), /Metro exited before it was ready; its output is above/);
    await waitForMetro({ metro: { running: () => true }, port, projectRoot: other, startMs: 5_000 });
    await waitForMetro({ metro: { running: () => true }, port, projectRoot: other, host: "127.0.0.1", startMs: 5_000 });
  } finally {
    await new Promise((resolveClose) => server.close(resolveClose));
  }
});

test("the emulator reaches the host only on 127.0.0.1, so a Metro listening on ::1 alone is not ready for Android", async () => {
  const server = createHttpServer((request, response) => { response.setHeader("X-React-Native-Project-Root", encodeURI(scratch)); response.end("packager-status:running"); });
  const listening = await new Promise((resolveListen) => { server.once("error", () => resolveListen(false)); server.listen(0, "::1", () => resolveListen(true)); });
  if (!listening) return;
  const { port } = server.address();
  try {
    await waitForMetro({ metro: { running: () => true }, port, projectRoot: scratch, startMs: 5_000 });
    await assert.rejects(waitForMetro({ metro: { running: () => true }, port, projectRoot: scratch, host: "127.0.0.1", startMs: 1_000 }), new RegExp(`not ready on http://127\\.0\\.0\\.1:${port}`));
  } finally {
    await new Promise((resolveClose) => server.close(resolveClose));
  }
});

function phoneRun(app, env, answers = {}) {
  const calls = [];
  const groups = [];
  const run = async (program, args) => {
    calls.push([program, ...args].join(" "));
    const answer = Object.entries(answers).find(([prefix]) => [program, ...args].join(" ").startsWith(prefix));
    return answer ? answer[1] : { code: 0, stdout: "", stderr: "" };
  };
  const launch = (program, args, options) => {
    calls.push(`metro ${args.join(" ")} ${options.env.EXPO_PUBLIC_MINICODE_SOURCE ?? options.env.EXPO_PUBLIC_MINIBOT_SOURCE}:${options.env.EXPO_PUBLIC_MINICODE_CASE ?? options.env.EXPO_PUBLIC_MINIBOT_CASE} output=${options.output} NODE_OPTIONS=${options.env.NODE_OPTIONS ?? ""}`);
    const launched = launchGroup(FAKE_METRO, [], { output: "ignore", env: { ...process.env, DEMO_TEST_ROOT: phoneIdentity(app).dir, ...env } });
    groups.push(launched.group);
    return launched;
  };
  return { calls, groups, deps: { run, launch, log() {} } };
}

test("an explicit simulator restarts the installed debug app on this Metro, and Ctrl-C closes it before Metro", async () => {
  const port = await freePort();
  const simulator = "00000000-0000-4000-8000-000000000001";
  const phone = phoneRun("minicode", { DEMO_TEST_PORT: String(port) }, { "xcrun simctl list devices booted --json": { code: 0, stdout: JSON.stringify({ devices: { "iOS 26": [{ udid: simulator, state: "Booted" }] } }), stderr: "" } });
  const controller = new AbortController();
  const result = runPhone({ app: "minicode", platform: "ios", case: "agents", device: simulator }, { ...phone.deps, port, signal: controller.signal });
  const deadline = Date.now() + GONE_MS;
  while (!phone.calls.some((call) => call.startsWith("xcrun simctl launch"))) { assert.ok(Date.now() < deadline, phone.calls.join("\n")); await sleep(20); }
  controller.abort();
  assert.equal(await result, 130);
  assert.deepEqual(phone.calls, [
    "xcrun simctl list devices booted --json",
    `xcrun simctl get_app_container ${simulator} com.mikeben.minicode.public app`,
    `metro start --localhost --port ${port} host-mock:agents output=inherit NODE_OPTIONS=${process.env.NODE_OPTIONS ?? ""}`,
    `xcrun simctl launch --terminate-running-process ${simulator} com.mikeben.minicode.public -RCT_jsLocation localhost:${port}`,
    `xcrun simctl terminate ${simulator} com.mikeben.minicode.public`,
  ]);
  await gone(phone.groups[0], "metro");
});

test("Android serves the build's compiled port 8081 on 127.0.0.1 without adb reverse; Metro exiting closes the emulator's app; no device means nothing is opened", async () => {
  const port = await freePort();
  const phone = phoneRun("minibot", { DEMO_TEST_PORT: String(port), DEMO_TEST_METRO_EXIT: "1500" }, {
    "adb devices": { code: 0, stdout: "List of devices attached\nemulator-5554\tdevice\n", stderr: "" },
    "adb -s emulator-5554 shell pm path": { code: 0, stdout: "package:/data/app/base.apk\n", stderr: "" },
  });
  const ready = [];
  const tracked = (options) => { ready.push(`${options.host}:${options.port}`); return waitForMetro(options); };
  assert.equal(await runPhone({ app: "minibot", platform: "android", case: "turn-error", device: "emulator-5554" }, { ...phone.deps, port, ready: tracked }), 1);
  assert.deepEqual(phone.calls.slice(2), [
    `metro start --localhost --port ${port} host-mock:turn-error output=inherit NODE_OPTIONS=${[process.env.NODE_OPTIONS, "--dns-result-order=ipv4first"].filter(Boolean).join(" ")}`,
    "adb -s emulator-5554 shell am start -S -n com.mikeben.minibot.public/.MainActivity",
    "adb -s emulator-5554 shell am force-stop com.mikeben.minibot.public",
  ]);
  assert.deepEqual(ready, [`127.0.0.1:${port}`]);
  let defaultPort;
  await assert.rejects(runPhone({ app: "minibot", platform: "android", case: "home" }, { ...phone.deps, probe: async (asked) => { defaultPort = asked; return true; } }), /already answers/);
  assert.equal(defaultPort, 8081);
  const quiet = phoneRun("minibot", { DEMO_TEST_PORT: String(port), DEMO_TEST_METRO_EXIT: "1500" });
  assert.equal(await runPhone({ app: "minibot", platform: "ios", case: "populated" }, { ...quiet.deps, port }), 1);
  assert.deepEqual(quiet.calls, [`metro start --localhost --port ${port} host-mock:populated output=inherit NODE_OPTIONS=${process.env.NODE_OPTIONS ?? ""}`]);
});

test("a physical phone, a missing app or a busy port is refused before Metro starts", async () => {
  const port = await freePort();
  const launch = refuse("Metro");
  const missing = async (program) => ({ code: 127, stdout: "", stderr: `spawn ${program} ENOENT` });
  await assert.rejects(runPhone({ app: "minibot", platform: "android", case: "home", device: "emulator-5554" }, { run: missing, launch, port }), /`adb devices` exited 127: spawn adb ENOENT; the Android demo needs adb/);
  await assert.rejects(runPhone({ app: "minicode", platform: "ios", case: "agents", device: "sim" }, { run: missing, launch, port }), /`xcrun simctl list devices booted --json` exited 127: spawn xcrun ENOENT; the iOS demo needs Xcode's simctl/);
  await assert.rejects(runPhone({ app: "minibot", platform: "android", case: "populated", device: "R58M123ABC" }, { run: async () => ({ code: 0, stdout: "", stderr: "" }), launch, port }), /not an Android emulator serial/);
  await assert.rejects(runPhone({ app: "minicode", platform: "ios", case: "agents", device: "00008110-000A" }, { run: async () => ({ code: 0, stdout: JSON.stringify({ devices: {} }), stderr: "" }), launch, port }), /is not a booted iOS Simulator/);
  const booted = { code: 0, stdout: JSON.stringify({ devices: { r: [{ udid: "sim" }] } }), stderr: "" };
  await assert.rejects(runPhone({ app: "minicode", platform: "ios", case: "agents", device: "sim" }, { run: async (_program, args) => (args[1] === "list" ? booted : { code: 2, stdout: "", stderr: "No such app" }), launch, port }), /debug app com\.mikeben\.minicode\.public is not installed on sim; build and install it once: pnpm --filter @minicode\/minicode-mobile exec expo run:ios/);
  const server = createServer();
  await new Promise((resolveListen) => server.listen(port, "127.0.0.1", resolveListen));
  try {
    await assert.rejects(runPhone({ app: "minicode", platform: "ios", case: "agents" }, { launch, port, log() {} }), new RegExp(`port ${port} already answers on 127\\.0\\.0\\.1`));
  } finally {
    await new Promise((resolveClose) => server.close(resolveClose));
  }
});

const HELD_CLEANUP = script("held-cleanup.mjs", `
import { createInterface } from "node:readline";
import { main } from ${JSON.stringify(new URL("./demo.mjs", import.meta.url).href)};
const lines = createInterface({ input: process.stdin });
process.exitCode = await main(["--app", "minibot"], { desktop: async (_choice, { signal }) => {
  console.log("running");
  await new Promise((resolveAbort) => signal.addEventListener("abort", resolveAbort, { once: true }));
  console.log("cleaning");
  await new Promise((resolveLine) => lines.once("line", resolveLine));
  console.log("cleaned");
  return 130;
} });
lines.close();
`);

test("Ctrl-C pressed again while cleanup runs leaves the launcher to finish its cleanup", async () => {
  const child = spawn(process.execPath, [HELD_CLEANUP], { stdio: ["pipe", "pipe", "inherit"] });
  const ended = new Promise((resolveExit) => child.once("exit", (code, signal) => resolveExit({ code, signal })));
  let printed = "";
  child.stdout.on("data", (chunk) => { printed += chunk; });
  const until = async (line) => {
    const deadline = Date.now() + GONE_MS;
    while (!printed.includes(line)) { assert.ok(Date.now() < deadline, `never printed ${line}: ${printed}`); await sleep(20); }
  };
  try {
    await until("running");
    child.kill("SIGINT");
    await until("cleaning");
    child.kill("SIGINT");
    child.kill("SIGINT");
    child.stdin.write("release\n");
    assert.deepEqual(await ended, { code: 130, signal: null });
    assert.equal(printed, "running\ncleaning\ncleaned\n");
  } finally {
    child.kill("SIGKILL");
  }
});
