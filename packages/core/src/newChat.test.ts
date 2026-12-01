import { describe, expect, it } from "vitest";
import reuseVectors from "./newChat.reuse-vectors.json";
import type { ModelDefaults } from "@minicode/protocol";
import type { HarnessId } from "./labels";
import { fixedNewChatDefaults, HARNESS_ORDER, newChatAccess, projectModelSettings, resolveNewChat, reuseLastUsedDefaults, reusesLastUsed, type NewChatInputs, type NewChatModel } from "./newChat";

const effort = (value: string) => ({ id: "effort", value, options: [{ value: "low" }, { value: "high" }, { value: "max" }] });

it("new-chat reuse requires every default source to be empty", () => {
  for (const { defaults, reuse } of reuseVectors) {
    expect(reusesLastUsed(defaults as ModelDefaults), JSON.stringify(defaults)).toBe(reuse);
  }
});
const CATALOG: Record<HarnessId, NewChatModel[]> = {
  claude: [{ id: "claude:sonnet", settings: [effort("high")] }, { id: "claude:opus", settings: [effort("high")] }, { id: "claude:haiku" }],
  codex: [{ id: "codex:gpt", settings: [effort("low")] }, { id: "codex:mini" }],
  opencode: [{ id: "opencode:glm" }],
  pi: [{ id: "pi:aion" }],
};

function inputs(change: Partial<NewChatInputs> = {}): NewChatInputs {
  return {
    defaults: { defaultModels: {}, defaultModelSettings: {} },
    lastUsed: { settingsByHarness: {} },
    pickerHidden: [],
    installed: [...HARNESS_ORDER],
    catalog: (harness) => ({ models: CATALOG[harness], defaultModelId: `${harness === "claude" ? "claude:sonnet" : CATALOG[harness][0]!.id}` }),
    ...change,
  };
}
const choice = (change: Partial<NewChatInputs> = {}) => {
  const result = resolveNewChat(inputs(change));
  if (!result.choice) throw new Error("expected a choice");
  return result.choice;
};

describe("harness", () => {
  it("takes the machine's default first", () => {
    expect(choice({ defaults: { defaultHarness: "codex", defaultModels: {} }, lastUsed: { harness: "opencode" } }).harness).toBe("codex");
  });
  it("then the last used", () => {
    expect(choice({ lastUsed: { harness: "opencode" } }).harness).toBe("opencode");
  });
  it("then the first of HARNESS_ORDER, without a fallback note", () => {
    expect(choice()).toMatchObject({ harness: "claude" });
    expect(choice().fellBack).toBeUndefined();
  });
  it("skips one that isn't installed, wrapping through HARNESS_ORDER", () => {
    expect(choice({ defaults: { defaultHarness: "pi", defaultModels: {} }, installed: ["claude", "codex"] })).toMatchObject({
      harness: "claude", fellBack: { from: "pi", reason: "notInstalled" },
    });
  });
  it("skips one hidden from the machine's picker", () => {
    expect(choice({ defaults: { defaultHarness: "claude", defaultModels: {} }, pickerHidden: ["claude"] })).toMatchObject({
      harness: "codex", fellBack: { from: "claude", reason: "hidden" },
    });
  });
  it("skips one whose catalog has no models", () => {
    const catalog: NewChatInputs["catalog"] = (harness) => ({ models: harness === "claude" ? [] : CATALOG[harness] });
    expect(choice({ lastUsed: { harness: "claude" }, catalog })).toMatchObject({ harness: "codex", fellBack: { from: "claude", reason: "noModels" } });
  });
});

describe("model", () => {
  const onClaude = { defaults: { defaultHarness: "claude", defaultModels: { claude: "claude:haiku" } } } as const;
  it("takes the machine's default model first", () => {
    expect(choice({ ...onClaude, lastUsed: { harness: "claude", model: "claude:opus" } }).model).toBe("claude:haiku");
  });
  it("then the last used model of that harness only", () => {
    expect(choice({ lastUsed: { harness: "claude", model: "claude:opus" } }).model).toBe("claude:opus");
    expect(choice({ defaults: { defaultHarness: "codex", defaultModels: {} }, lastUsed: { harness: "claude", model: "claude:opus" } }).model).toBe("codex:gpt");
  });
  it("then the catalog's default", () => {
    expect(choice().model).toBe("claude:sonnet");
  });
  it("then the first catalog model", () => {
    const catalog: NewChatInputs["catalog"] = (harness) => ({ models: CATALOG[harness] });
    expect(choice({ lastUsed: { harness: "codex" }, catalog }).model).toBe("codex:gpt");
  });
  it("skips a saved model the catalog no longer offers", () => {
    expect(choice({ defaults: { defaultHarness: "claude", defaultModels: { claude: "claude:retired" } }, lastUsed: { harness: "claude", model: "claude:opus" } }).model).toBe("claude:opus");
  });
});

it("projects only supplied settings, keeping offered values or their defaults without mutating inputs", () => {
  const settings = Object.freeze([Object.freeze(effort("high"))]);
  const values = Object.freeze({ effort: "low", unrelated: "true" });
  expect(projectModelSettings(settings, values)).toEqual({ effort: "low" });
  expect(projectModelSettings(settings, { effort: "retired" })).toEqual({ effort: "high" });
  expect(projectModelSettings(settings)).toEqual({ effort: "high" });
  expect(projectModelSettings([], values)).toEqual({});
  expect(values).toEqual({ effort: "low", unrelated: "true" });
});

describe("settings", () => {
  const all = {
    defaults: { defaultModels: {}, defaultModelSettings: { claude: { effort: "low" } } },
    lastUsed: { settingsByHarness: { claude: { effort: "high" } } },
  };
  it("takes the machine's default first", () => {
    expect(choice(all).modelSettings).toEqual({ effort: "low" });
  });
  it("then the last used", () => {
    expect(choice({ lastUsed: all.lastUsed }).modelSettings).toEqual({ effort: "high" });
  });
  it("then the model's own default", () => {
    expect(choice({ lastUsed: { harness: "codex", settingsByHarness: {} } }).modelSettings).toEqual({ effort: "low" });
  });
  it("skips a value the model doesn't offer, and settings the model doesn't have", () => {
    expect(choice({ ...all, defaults: { defaultModels: {}, defaultModelSettings: { claude: { effort: "ultra", fast: "true" } } } }).modelSettings).toEqual({ effort: "high" });
  });
});

it("has no choice without an installed, visible CLI with models", () => {
  expect(resolveNewChat(inputs({ installed: ["claude", "codex"], pickerHidden: ["claude", "codex"] }))).toEqual({ choice: null, reason: "noUsableCli" });
});

describe("reuse last used (D251)", () => {
  // Defect: the toggle reads "reuse" while a stored default still decides new chats.
  it.each([
    [{ defaultModels: {}, defaultModelSettings: {} }, true],
    [{}, true],
    [{ defaultHarness: "claude", defaultModels: {}, defaultModelSettings: {} }, false],
    [{ defaultModels: { codex: "codex:gpt" }, defaultModelSettings: {} }, false],
    [{ defaultModels: {}, defaultModelSettings: { claude: { effort: "max" } } }, false],
    [{ defaultModels: {}, defaultModelSettings: {}, runtimeMode: "auto" as const }, false],
  ])("%j reuses: %s", (defaults, reuses) => {
    expect(reusesLastUsed(defaults)).toBe(reuses);
  });

  // Defect: a fixed choice still loses to the last used one, or carries another harness's model.
  it("a fixed choice decides new chats over the last used one", () => {
    const fixed = fixedNewChatDefaults({ harness: "codex", model: "codex:mini", modelSettings: {} }, "full-access");
    expect(choice({ defaults: fixed, lastUsed: { harness: "claude", model: "claude:opus", settingsByHarness: {} } })).toEqual({ harness: "codex", model: "codex:mini", modelSettings: {} });
    expect(newChatAccess(fixed, { settingsByHarness: {}, runtimeMode: "auto" })).toBe("full-access");
  });

  // Defect: reusing ignores the last access picked, or an unknown stored mode leaks into a chat.
  it("reusing takes the last used access, and Supervised without a known one", () => {
    expect(newChatAccess(reuseLastUsedDefaults(), { settingsByHarness: {}, runtimeMode: "auto" })).toBe("auto");
    expect(newChatAccess({ runtimeMode: "unknown" }, { settingsByHarness: {} })).toBe("supervised");
  });
});
