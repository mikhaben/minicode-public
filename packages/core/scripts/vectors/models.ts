import type { AgentModel, FallbackModel, HostModelCatalog, ModelSetting } from "@minicode/protocol";
import type { HarnessId } from "../../src/labels";
import { createModelCatalogStore, type ModelCatalogState } from "../../src/modelCatalog";
import { isEffortSettingId, menuVisibleSettings } from "../../src/modelSettings";
import { projectModelSettings } from "../../src/newChat";
import {
  addFallback,
  applyFallbackAction,
  canAddFallback,
  fallbackActionOf,
  fallbackActions,
  fallbackLimitText,
  moveFallback,
  nextFallbackCandidate,
  pickedFallback,
  removeFallback,
  replaceFallback,
} from "../../src/fallbackModels";
import {
  matchesModelQuery,
  modelPickerView,
  modelProvider,
  pickerHarnesses,
  toggledFavorites,
  type ModelPickerTab,
} from "../../src/modelPicker";

const vectorFile = (cases: { input: unknown; output: unknown }[]) => `${JSON.stringify(cases, null, 2)}\n`;
const json = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

const select = (id: string, value: string, options: string[]): ModelSetting => ({
  id, label: id, kind: "select", value, options: options.map((option) => ({ value: option, label: option.toUpperCase() })),
});
const toggle = (id: string, value: string): ModelSetting => ({
  id, label: id, kind: "toggle", value, options: [{ value: "on", label: "On" }, { value: "off", label: "Off" }],
});
const model = (harness: HarnessId, id: string, name: string, extra: Partial<AgentModel> = {}): AgentModel => ({ id: `${harness}:${id}`, harness, name, ...extra });

const OPUS = model("claude", "opus", "Opus", { settings: [select("effort", "high", ["low", "medium", "high", "xhigh"])] });
const SONNET = model("claude", "sonnet", "Sonnet", { settings: [select("effort", "medium", ["low", "medium", "high"])] });
const HAIKU = model("claude", "haiku", "Haiku");
const GPT = model("codex", "gpt-6", "GPT-6", { settings: [select("reasoning", "medium", ["low", "medium", "high"]), toggle("fast", "off")] });
const OC_ZEN = model("opencode", "zen-1", "Zen 1", { nativeId: "opencode/zen-1", settings: [select("variant", "default", ["default", "max"]), select("agent", "build", ["build", "plan"])] });
const OC_ROUTER = model("opencode", "or-claude", "Claude via OpenRouter", { nativeId: "openrouter/anthropic/claude" });
const OC_NEW = model("opencode", "acme-x", "Acme X", { nativeId: "acme-labs/x" });
const OC_BARE = model("opencode", "bare", "Bare", { nativeId: "bare" });
const OC_ZEN_2 = model("opencode", "zen-2", "Zen 2", { nativeId: "opencode/zen-2" });
const PI_GIVEN = model("pi", "kimi", "Kimi", { nativeId: "kimi-coding/k2", provider: { id: "moonshot", name: "Moonshot Given" } });
const PI_XAI = model("pi", "grok", "Grok", { nativeId: "xai/grok-5" });

const MODELS: Partial<Record<HarnessId, AgentModel[]>> = {
  claude: [OPUS, SONNET, HAIKU],
  codex: [GPT],
  opencode: [OC_ZEN, OC_ROUTER, OC_NEW, OC_ZEN_2, OC_BARE],
  pi: [PI_GIVEN, PI_XAI],
};
const MANY: AgentModel[] = Array.from({ length: 16 }, (_, index) => model("codex", `m${index}`, `Model ${index}`, index === 7 ? { nativeId: "special/m7" } : {}));
const ALL: HarnessId[] = ["claude", "codex", "opencode", "pi"];

type ViewInput = {
  tab?: ModelPickerTab; query: string; models: Partial<Record<HarnessId, AgentModel[]>>; harnesses: HarnessId[]; favorites: string[]; current?: { id: string; harness: string };
};
const VIEWS: ViewInput[] = [
  { query: "", models: MODELS, harnesses: ALL, favorites: [] },
  { query: "", models: MODELS, harnesses: ["codex", "pi"], favorites: [] },
  { query: "", models: MODELS, harnesses: [], favorites: [] },
  { query: "", models: MODELS, harnesses: ALL, favorites: [SONNET.id], current: { id: SONNET.id, harness: "claude" } },
  { query: "", models: MODELS, harnesses: ALL, favorites: [OPUS.id], current: { id: GPT.id, harness: "codex" } },
  { query: "", models: MODELS, harnesses: ["claude"], favorites: [], current: { id: GPT.id, harness: "codex" } },
  { tab: "favorites", query: "", models: MODELS, harnesses: ["claude", "pi"], favorites: [GPT.id, PI_XAI.id, "claude:gone", OPUS.id] },
  { tab: "opencode", query: "", models: MODELS, harnesses: ALL, favorites: [] },
  { tab: "opencode", query: "", models: MODELS, harnesses: ["claude"], favorites: [] },
  { tab: "pi", query: "zen", models: MODELS, harnesses: ALL, favorites: [] },
  { tab: "pi", query: "", models: MODELS, harnesses: ALL, favorites: [] },
  { tab: "codex", query: "  model 1 ", models: { ...MODELS, codex: MANY }, harnesses: ALL, favorites: [] },
  { tab: "codex", query: "special", models: { ...MODELS, codex: MANY }, harnesses: ALL, favorites: [] },
  { tab: "codex", query: "nothing at all", models: { ...MODELS, codex: MANY }, harnesses: ALL, favorites: [] },
  { tab: "codex", query: "codex", models: { ...MODELS, codex: MANY.slice(0, 15) }, harnesses: ALL, favorites: [] },
];
const QUERIES: { model: AgentModel; query: string }[] = [
  { model: OPUS, query: "" },
  { model: OPUS, query: "  OPUS " },
  { model: OPUS, query: "claude code" },
  { model: OC_ROUTER, query: "openrouter" },
  { model: OC_NEW, query: "acme labs" },
  { model: PI_GIVEN, query: "moonshot given" },
  { model: GPT, query: "gpt-7" },
];
const HARNESS_CASES: { installed: HarnessId[]; hidden: string[] }[] = [
  { installed: ALL, hidden: [] },
  { installed: ["pi", "claude"], hidden: [] },
  { installed: ALL, hidden: ["codex", "unknown"] },
];
const FAVORITE_TOGGLES: { favorites: { harness: string; model: string }[]; model: AgentModel }[] = [
  { favorites: [], model: OPUS },
  { favorites: [{ harness: "claude", model: OPUS.id }, { harness: "codex", model: GPT.id }], model: OPUS },
  { favorites: [{ harness: "codex", model: GPT.id }], model: OPUS },
];

const SETTINGS_MODELS: AgentModel[] = [OPUS, GPT, OC_ZEN, HAIKU, model("opencode", "plain", "Plain", { settings: [select("agent", "build", ["build"])] })];
const EFFORT_IDS = ["effort", "reasoning", "reasoningEffort", "thinking", "variant", "agent", "fast", "Effort"];
const PROJECTIONS: { model: AgentModel; values?: Record<string, string> }[] = [
  { model: OPUS },
  { model: OPUS, values: { effort: "xhigh" } },
  { model: SONNET, values: { effort: "xhigh" } },
  { model: SONNET, values: { effort: "max", stray: "x" } },
  { model: GPT, values: { reasoning: "high", fast: "on" } },
  { model: GPT, values: { reasoning: "extra-high", fast: "maybe" } },
  { model: HAIKU, values: { effort: "high" } },
];

const fallback = (harness: HarnessId, id: string, modelSettings?: Record<string, string>): FallbackModel =>
  ({ harness, model: `${harness}:${id}`, ...(modelSettings ? { modelSettings } : {}) });
const A = fallback("claude", "opus", { effort: "high" });
const B = fallback("codex", "gpt-6");
const C = fallback("pi", "grok");
const D = fallback("opencode", "zen-1");
const E = fallback("claude", "sonnet");
const F = fallback("claude", "haiku");
type FallbackCase =
  | { op: "add"; list: FallbackModel[]; entry: FallbackModel }
  | { op: "replace"; list: FallbackModel[]; index: number; entry: FallbackModel }
  | { op: "remove"; list: FallbackModel[]; index: number }
  | { op: "move"; list: FallbackModel[]; index: number; delta: number }
  | { op: "apply"; list: FallbackModel[]; index: number; action: "up" | "down" | "remove" }
  | { op: "actions"; index: number; length: number }
  | { op: "actionOf"; label?: string }
  | { op: "limit"; list: FallbackModel[] }
  | { op: "next"; list: FallbackModel[]; candidates: FallbackModel[]; primary?: FallbackModel }
  | { op: "picked"; picked: { harness: HarnessId; id: string }; previous?: FallbackModel };
const FALLBACKS: FallbackCase[] = [
  { op: "add", list: [A], entry: B },
  { op: "add", list: [A, B], entry: fallback("codex", "gpt-6", { reasoning: "high" }) },
  { op: "add", list: [A, B, C, D, E], entry: F },
  { op: "replace", list: [A, B, C], index: 1, entry: D },
  { op: "replace", list: [A, B, C], index: 1, entry: C },
  { op: "replace", list: [A, B, C], index: 1, entry: fallback("codex", "gpt-6", { reasoning: "low" }) },
  { op: "remove", list: [A, B, C], index: 0 },
  { op: "remove", list: [A, B, C], index: 5 },
  { op: "move", list: [A, B, C], index: 0, delta: 1 },
  { op: "move", list: [A, B, C], index: 2, delta: -2 },
  { op: "move", list: [A, B, C], index: 0, delta: -1 },
  { op: "move", list: [A, B, C], index: 2, delta: 1 },
  { op: "move", list: [A, B, C], index: 3, delta: -1 },
  { op: "apply", list: [A, B, C], index: 1, action: "up" },
  { op: "apply", list: [A, B, C], index: 1, action: "down" },
  { op: "apply", list: [A, B, C], index: 1, action: "remove" },
  { op: "actions", index: 0, length: 1 },
  { op: "actions", index: 0, length: 3 },
  { op: "actions", index: 1, length: 3 },
  { op: "actions", index: 2, length: 3 },
  { op: "actionOf", label: "Move down" },
  { op: "actionOf", label: "move down" },
  { op: "actionOf" },
  { op: "limit", list: [A, B, C, D] },
  { op: "limit", list: [A, B, C, D, E] },
  { op: "next", list: [A], candidates: [A, B, C], primary: B },
  { op: "next", list: [A, B], candidates: [A, B] },
  { op: "next", list: [], candidates: [fallback("claude", "opus"), C] },
  { op: "picked", picked: { harness: "claude", id: "claude:sonnet" }, previous: A },
  { op: "picked", picked: { harness: "codex", id: "codex:gpt-6" }, previous: A },
  { op: "picked", picked: { harness: "pi", id: "pi:grok" } },
];

function fallbackOutput(input: FallbackCase): unknown {
  switch (input.op) {
    case "add": return addFallback(input.list, input.entry);
    case "replace": return replaceFallback(input.list, input.index, input.entry);
    case "remove": return removeFallback(input.list, input.index);
    case "move": return moveFallback(input.list, input.index, input.delta);
    case "apply": return applyFallbackAction(input.list, input.index, input.action);
    case "actions": return fallbackActions(input.index, input.length);
    case "actionOf": return fallbackActionOf(input.label) ?? null;
    case "limit": return { canAdd: canAddFallback(input.list), text: fallbackLimitText(input.list) ?? null };
    case "next": return nextFallbackCandidate(input.list, input.candidates, input.primary) ?? null;
    case "picked": return pickedFallback(input.picked, input.previous);
  }
}

type CatalogStep =
  | { harness: HarnessId; read: HostModelCatalog }
  | { harness: HarnessId; fail: string };
const catalog = (models: Partial<Record<HarnessId, AgentModel[]>>, errors: Partial<Record<HarnessId, string>> = {}): HostModelCatalog =>
  ({ models, errors }) as HostModelCatalog;
const CATALOGS: { name: string; steps: CatalogStep[] }[] = [
  { name: "each harness loads, then the catalog is ready", steps: [
    { harness: "claude", read: catalog({ claude: [OPUS, SONNET] }) },
    { harness: "codex", read: catalog({ codex: [GPT] }) },
    { harness: "opencode", read: catalog({ opencode: [OC_ZEN] }) },
    { harness: "pi", read: catalog({}, { pi: "pi is not signed in" }) },
  ] },
  { name: "a failed refresh keeps the list it had beside the error", steps: [
    { harness: "claude", read: catalog({ claude: [OPUS] }) },
    { harness: "claude", read: catalog({}, { claude: "rate limited" }) },
    { harness: "claude", read: catalog({ claude: [SONNET] }) },
  ] },
  { name: "an answer that names no list for the harness reads as empty", steps: [
    { harness: "codex", read: catalog({ claude: [OPUS] }) },
  ] },
  { name: "a thrown read fails the harness and keeps its models", steps: [
    { harness: "pi", read: catalog({ pi: [PI_XAI] }) },
    { harness: "pi", fail: "socket closed" },
    { harness: "pi", read: catalog({ pi: [PI_XAI] }) },
  ] },
  { name: "an unchanged answer publishes nothing new", steps: [
    { harness: "codex", read: catalog({ codex: [GPT] }) },
    { harness: "codex", read: catalog({ codex: [GPT] }) },
  ] },
];

async function catalogTrace(steps: CatalogStep[]): Promise<ModelCatalogState[]> {
  const queue = [...steps];
  const store = createModelCatalogStore(async () => {
    const step = queue.shift();
    if (!step) throw new Error("no read left");
    if ("fail" in step) throw new Error(step.fail);
    return step.read;
  });
  let online: ((value: boolean) => void) | undefined;
  store.attach(undefined, (_topic, _params, handlers) => {
    (handlers as { snapshot: (value: { harnesses: string[] }) => void }).snapshot({ harnesses: [] });
    return { close() {} } as never;
  }, (changed) => { online = changed; return () => {}; });
  online!(true);
  const scope = store.scope(undefined);
  const states: ModelCatalogState[] = [json(scope.getSnapshot())];
  scope.subscribe(() => {
    const next = json(scope.getSnapshot());
    if (JSON.stringify(next) !== JSON.stringify(states.at(-1))) states.push(next);
  });
  for (const step of steps) await scope.load([step.harness], true);
  return states;
}

export const MODEL_VECTORS: Record<string, () => string | Promise<string>> = {
  "models/picker": () =>
    vectorFile([
      ...VIEWS.map((input) => ({ input: { view: input }, output: json(modelPickerView(input)) })),
      ...QUERIES.map((input) => ({ input: { match: input }, output: matchesModelQuery(input.model, input.query) })),
      ...Object.values(MODELS).flat().map((value) => ({ input: { provider: value }, output: modelProvider(value) ?? null })),
      ...HARNESS_CASES.map((input) => ({ input: { harnesses: input }, output: pickerHarnesses((harness) => input.installed.includes(harness), input.hidden) })),
      ...FAVORITE_TOGGLES.map((input) => ({ input: { toggle: input }, output: toggledFavorites(input.favorites, input.model) })),
    ]),
  "models/settings": () =>
    vectorFile([
      ...EFFORT_IDS.map((id) => ({ input: { effortId: id }, output: isEffortSettingId(id) })),
      ...SETTINGS_MODELS.map((value) => ({ input: { menu: value }, output: menuVisibleSettings(value).map((setting) => setting.id) })),
      ...PROJECTIONS.map((input) => ({ input: { project: input }, output: projectModelSettings(input.model.settings ?? [], input.values) })),
    ]),
  "models/fallbacks": () => vectorFile(FALLBACKS.map((input) => ({ input, output: json(fallbackOutput(input)) }))),
  "models/catalog": async () =>
    vectorFile(await Promise.all(CATALOGS.map(async (input) => ({ input, output: await catalogTrace(input.steps) })))),
};
