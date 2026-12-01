import { expect, it } from "vitest";
import { isKnownBlock, type HostSession } from "@minicode/protocol";
import { createManualScheduler, createMockHost } from "./index";

async function limited() {
  const manual = createManualScheduler();
  const epoch = 1791464399000;
  const source = createMockHost({ scenario: "demo", scheduler: { now: () => epoch + manual.now(), setTimeout: manual.setTimeout } });
  const row = (await source.call("sessions.list", { projectId: "project-minicode" })).find(row => row.id === "session-rich")!;
  let value!: HostSession;
  source.subscribe("session", { sessionId: row.id }, {
    snapshot: sync => { if (sync.kind === "snapshot") value = sync.value; },
    event: sync => {
      if (sync.kind !== "delta") return;
      const blocks = new Map(value.session.blocks?.map(block => [block.id, block]));
      for (const block of sync.blocks) blocks.set(block.id, block);
      value = { ...sync.value, session: { ...sync.value.session, blocks: (sync.blockIds ?? value.session.blocks!.map(block => block.id)).map(id => blocks.get(id)!) } };
    },
  });
  manual.advance(0);
  return { source, manual, row, value: () => value, continues: () => value.session.blocks?.filter(isKnownBlock).filter(block => block.role === "user" && block.text === "Continue from where you left off.") };
}

it("keeps a reported limit across the deadline and reconnect, then resumes only on send", async () => {
  const f = await limited();
  const original = f.value().session.usageLimit;
  expect(original?.resetsAt).toBe(1791464400000);
  f.source.simulateReconnect();
  f.manual.advance(180_000);
  expect(f.continues()).toHaveLength(0);
  expect(f.value().session.usageLimit).toEqual(original);
  await f.source.call("sessions.send", { sessionId: f.row.id, text: "Continue from where you left off." });
  f.manual.advance(180_000);
  expect(f.continues()).toHaveLength(1);
  expect(f.value().session.usageLimit).toBeUndefined();
});

it("refuses a requested reset or timer even with dismiss, and Dismiss alone clears the notice", async () => {
  const f = await limited();
  const original = f.value().session.usageLimit;
  for (const retired of [{ resumeAtReset: true }, { resetsAt: 1 }]) {
    await expect(f.source.call("sessions.usageLimit.update", {
      sessionId: f.row.id, dismiss: true, ...retired,
    })).rejects.toMatchObject({ kind: "server", wire: { reason: "invalid_params" } });
    expect(f.value().session.usageLimit).toEqual(original);
  }
  await f.source.call("sessions.usageLimit.update", { sessionId: f.row.id, dismiss: true });
  f.manual.advance(180_000);
  expect(f.value().session.usageLimit).toBeUndefined();
  expect(f.continues()).toHaveLength(0);
});
