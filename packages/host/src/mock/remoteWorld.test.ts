import { expect, it } from "vitest";
import type { SettingsState } from "@minicode/protocol";
import { createMockHost } from "./host";
import { createManualScheduler } from "./scheduler";
import { createWireValidator } from "./validate.testHelpers";

const REMOTE = { env: "mock-remote" };

function host() {
  const scheduler = createManualScheduler();
  return Object.assign(createMockHost({ scenario: "demo", scheduler, validate: createWireValidator() }), { scheduler });
}

it("a forwarded provider inspection returns the remote CLI path", async () => {
  const mock = host();
  expect((await mock.call("providers.inspect", { provider: "claude" }, REMOTE)).path).toBe("/home/demo/.local/bin/claude");
  expect((await mock.call("providers.inspect", { provider: "claude" })).path).toBe("/mock/bin/claude");
});

// Catches one settings store shared by both machines.
it("a settings write to the remote world leaves this computer's value", async () => {
  const mock = host();
  const hooks = async (env?: string) =>
    (await mock.call("settings.get", { keys: ["providers.claudeHooks"] }, env ? { env } : {})).values[0]!.value;
  expect(await hooks(REMOTE.env)).toBe(false);
  expect(await hooks()).toBe(true);

  const local: SettingsState[] = [];
  const subscription = mock.subscribe("settings", {}, { snapshot: (value) => local.push(value), event: (value) => local.push(value) });
  mock.scheduler.advance(0);
  await mock.call("settings.set", { key: "providers.claudeHooks", value: true }, REMOTE);
  await mock.call("settings.set", { key: "agents.disableBuiltinSubagents", value: true }, REMOTE);
  mock.scheduler.advance(0);
  subscription.close();

  expect(await hooks(REMOTE.env)).toBe(true);
  const manage = await mock.call("settings.get", { keys: ["agents.disableBuiltinSubagents"] });
  expect(manage.values[0]!.value).toBe(false);
  expect(local).toHaveLength(1);
});
