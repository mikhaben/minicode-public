import { defaultBackendSettings, harnessTitle, HARNESSES, isEffortSettingId, menuVisibleSettings, newChatAccess, pickerHarnesses, projectModelSettings, resolveNewChat, type HarnessId } from "@minicode/core";
import type { AgentModel, FallbackModel, FavoriteModel, HostModelCatalog, MinibotProfile, ModelSetting, Settings } from "@minicode/protocol";
import type { AgentChoice } from "./home";

/**
 * What a machine offers to run Mini: its usable agent CLIs, their models, its starred models, how its new chats start (root D13),
 * and the backup models a turn continues on when its model can't serve it (backend model-fallback plan D390).
 */
export type AgentOptions =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ready"; catalog: HostModelCatalog; harnesses: HarnessId[]; favorites: FavoriteModel[]; choice: AgentChoice | null; fallbacks: FallbackModel[] };

const isHarness = (value: string): value is HarnessId => (HARNESSES as readonly string[]).includes(value);

/** A machine's agents from its settings and model catalog: the installed CLIs it doesn't hide, its `models.favorites`, its new-chat choice and its `models.fallbacks`. */
export function agentOptions(settings: Settings, catalog: HostModelCatalog): Extract<AgentOptions, { kind: "ready" }> {
  const fallback = defaultBackendSettings();
  const defaults = settings["models.defaults"] ?? fallback["models.defaults"], lastUsed = settings["models.lastUsed"] ?? fallback["models.lastUsed"];
  const hidden = (settings["models.pickerHidden"] ?? fallback["models.pickerHidden"]).filter(isHarness);
  const installed = (harness: HarnessId) => !catalog.errors[harness] && (catalog.models[harness]?.length ?? 0) > 0;
  const { choice } = resolveNewChat({ defaults, lastUsed, pickerHidden: hidden, installed: HARNESSES.filter(installed), catalog: harness => ({ models: catalog.models[harness] ?? [] }) });
  return { kind: "ready", catalog, harnesses: pickerHarnesses(installed, hidden), favorites: settings["models.favorites"] ?? fallback["models.favorites"],
    fallbacks: settings["models.fallbacks"] ?? fallback["models.fallbacks"],
    choice: choice && { harness: choice.harness, model: choice.model, modelSettings: choice.modelSettings, runtimeMode: newChatAccess(defaults, lastUsed) } };
}

/** What `sessions.configure` sets on the home besides its access. */
export type HomeAgent = { harness: string; model: string; modelSettings: Record<string, string> };
/**
 * The agent Engine applies on `harness`: `modelId`, else the machine's choice there, else the harness's first model.
 * Settings keep each value of `kept` the model offers; without `kept`, the machine's choice for its own model or the model's defaults.
 */
export function homeAgent(options: Extract<AgentOptions, { kind: "ready" }>, harness: string, modelId?: string, kept?: Record<string, string>): HomeAgent | undefined {
  const models = options.catalog.models[harness] ?? [], choice = options.choice?.harness === harness ? options.choice : null;
  const model = models.find(item => item.id === (modelId ?? choice?.model)) ?? (modelId ? undefined : models[0]);
  if (!model) return undefined;
  const modelSettings = !kept && choice?.model === model.id && choice.modelSettings ? choice.modelSettings : projectModelSettings(model.settings ?? [], kept);
  return { harness, model: model.id, modelSettings };
}
/** The agent a pick of `model` sets on `row`: a model on the same harness keeps the settings it offers, one on another harness starts from the machine's choice there or the model's defaults. */
export function pickedAgent(options: Extract<AgentOptions, { kind: "ready" }>, row: { harness: string; modelSettings?: Record<string, string> | null }, model: Pick<AgentModel, "harness" | "id">): HomeAgent | undefined {
  return homeAgent(options, model.harness, model.id, model.harness === row.harness ? row.modelSettings ?? {} : undefined);
}
/** The catalog model `row` runs, if the machine still lists it. */
export function rowModel(options: AgentOptions | undefined, row: { harness: string; model: string } | undefined): AgentModel | undefined {
  return options?.kind === "ready" && row ? options.catalog.models[row.harness]?.find(item => item.id === row.model) : undefined;
}
/** The question asked before a session moves to `harness`: the bot `name`'s home, or a side chat without one. */
export function switchQuestion(harness: string, name?: string): { title: string; body: string } {
  const to = harnessTitle(harness);
  return name ? { title: `Switch ${name} to ${to}?`, body: `${name} continues on ${to} with a summary of your recent conversation.` }
    : { title: `Switch this chat to ${to}?`, body: `This chat continues on ${to} with a summary of your recent conversation.` };
}
/** The agent a new side chat starts with (backend D358): the profile's own, else the home session's `home`. */
export function sideChatAgent(profile: Pick<MinibotProfile, "sideChatAgent"> | undefined, home: { harness: string; model: string; modelSettings?: Record<string, string> | null }): HomeAgent {
  const agent = profile?.sideChatAgent ?? home;
  return { harness: agent.harness, model: agent.model, modelSettings: agent.modelSettings ?? {} };
}
/** The select a model's effort is set with, if it offers one. */
export function effortSetting(model: AgentModel): ModelSetting | undefined {
  return menuVisibleSettings(model).find(setting => setting.kind === "select" && isEffortSettingId(setting.id));
}
/** An effort setting as a picker reads it: the current value and its label, every label, and the value a picked label means. */
export function effortChoice(effort: ModelSetting, settings: Readonly<Record<string, string>>) {
  const value = settings[effort.id] ?? effort.value;
  return { value, shown: effort.options.find(option => option.value === value)?.label ?? value ?? "", labels: effort.options.map(option => option.label), valueOf: (label: string) => effort.options.find(option => option.label === label)?.value };
}
