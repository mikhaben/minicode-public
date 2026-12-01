import { expect, it } from "vitest";
import { createManualScheduler, createMockHost } from "../index";
import { createWireValidator } from "../validate.testHelpers";
import { WORLD } from "../world";

function setup(scenario: "demo" | "empty" | "stress" = "demo") {
  const clock = createManualScheduler();
  return {
    clock,
    source: createMockHost({
      scenario,
      scheduler: clock,
      validate: createWireValidator(),
    }),
  };
}

it("claims updates once and replays the same command without starting another update", async () => {
  const { clock, source } = setup();
  expect(await source.call("providers.update.check", {})).toEqual({
    claimed: true,
  });
  expect(await source.call("providers.update.check", {})).toEqual({
    claimed: false,
  });
  const update = source.call(
    "providers.update.run",
    { provider: "claude" },
    { commandId: "update" },
  );
  await Promise.resolve();
  clock.advance(120);
  const binary = await update;
  expect(binary.version).toContain(
    (await source.call("providers.update.latest", { provider: "claude" }))
      .version,
  );
  expect(
    await source.call(
      "providers.update.run",
      { provider: "claude" },
      { commandId: "update" },
    ),
  ).toEqual(binary);
});

it("rejects unknown harnesses even when the name matches an object prototype property", async () => {
  const { source } = setup();
  await expect(source.call("providers.inspect", { provider: "constructor" })).rejects.toMatchObject({ wire: { reason: "unknown_harness" } });
});

it("reports updater failure and uncertain timeout with the daemon's distinct reasons", async () => {
  const { clock, source } = setup("stress");
  for (const provider of ["claude", "codex"] as const) {
    const result = source.call("providers.update.run", { provider });
    const check = expect(result).rejects.toMatchObject({
      wire: {
        reason: provider === "claude" ? "update_failed" : "update_timed_out",
        uncertain: provider === "codex",
      },
    });
    await Promise.resolve();
    clock.advance(120);
    await check;
  }
});

// Defect: a folder the CLI can't use is accepted as its data folder.
it("inspectFolder refuses a relative path and reports what a folder holds", async () => {
  const { source } = setup();
  await expect(source.call("providers.inspectFolder", { harness: "claude", path: "claude-work" }))
    .rejects.toMatchObject({ wire: { code: "bad_request", reason: "invalid_path" } });
  expect(await source.call("providers.inspectFolder", { harness: "claude", path: "~/.claude-work" }))
    .toEqual({ path: "/Users/demo/.claude-work", found: [".claude.json", "settings.json"] });
  expect(await source.call("providers.inspectFolder", { harness: "codex", path: "/Users/demo" }))
    .toEqual({ path: "/Users/demo", found: [], error: "no_markers" });
});

// Defect: the folder changes under a session that still runs in the old one.
it("setDataFolder refuses folder_in_use while a session of that CLI runs, then moves the CLI", async () => {
  const { clock, source } = setup();
  const projectId = WORLD.demo[0].id;
  const { sessionId } = await source.call("sessions.create", { projectId, harness: "claude", model: "claude:opus-5-5", runtimeMode: "supervised" }, { commandId: "create" });
  await source.call("sessions.send", { sessionId, text: "question please" }, { commandId: "prompt" });
  clock.advance(360);
  await expect(source.call("providers.setDataFolder", { harness: "claude", path: "~/.claude-work" }))
    .rejects.toMatchObject({ wire: { code: "conflict", reason: "folder_in_use" } });
  expect((await source.call("providers.inspect", { provider: "claude" })).dataFolder).toBe("/Users/demo/.claude");
  const { runId } = (await source.call("sessions.list", { projectId })).find((row) => row.id === sessionId)!;
  await source.call("sessions.cancel", { sessionId, runId: runId! });
  clock.advance(0);
  expect(await source.call("providers.setDataFolder", { harness: "codex", path: "~/.codex-work" }))
    .toEqual({ path: "/Users/demo/.codex-work", native: false });
  expect((await source.call("providers.inspect", { provider: "codex" })).dataFolder).toBe("/Users/demo/.codex-work");
  await expect(source.call("providers.setDataFolder", { harness: "opencode", path: "~/x" }))
    .rejects.toMatchObject({ wire: { reason: "folder_fixed" } });
  await expect(source.call("settings.set", { key: "providers.dataFolders", value: {} }))
    .rejects.toMatchObject({ wire: { reason: "use_set_data_folder" } });
});
