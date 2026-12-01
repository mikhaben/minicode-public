import type { LastUsedModel, ModelDefaults } from "@minicode/protocol";
import type { AccessMode, HarnessId } from "./labels";

/** `models.lastUsed` of a machine. */
export type ModelsLastUsed = LastUsedModel;

/** A catalog setting's default and offered values, without platform controls. */
export type NewChatModelSetting = {
  readonly id: string;
  readonly value: string;
  readonly options: readonly { readonly value: string }[];
};

/** What the resolver needs of a catalog model: its id and the settings it offers with their values. */
export type NewChatModel = {
  id: string;
  settings?: readonly NewChatModelSetting[];
};

function offeredSettingValue(setting: NewChatModelSetting, value: string | undefined): value is string {
  return value != null && setting.options.some((option) => option.value === value);
}

/** Keep only supplied settings, using an offered value or the catalog default for each. */
export function projectModelSettings(
  settings: readonly NewChatModelSetting[],
  values: Readonly<Record<string, string>> = {},
): Record<string, string> {
  return Object.fromEntries(settings.map((setting) => [
    setting.id,
    offeredSettingValue(setting, values[setting.id]) ? values[setting.id] : setting.value,
  ]));
}

/** Everything one machine says about how its new chats start (root D13). */
export type NewChatInputs = {
  /** `models.defaults` of the machine: explicit defaults only. */
  defaults: ModelDefaults;
  /** `models.lastUsed` of the machine. */
  lastUsed: ModelsLastUsed;
  /** `models.pickerHidden` of the machine. */
  pickerHidden: HarnessId[];
  installed: HarnessId[];
  catalog: (harness: HarnessId) => { models: NewChatModel[]; defaultModelId?: string };
};

export type NewChatChoice = {
  harness: HarnessId;
  model: string;
  modelSettings: Record<string, string>;
  /** The harness asked for wasn't usable, and why. */
  fellBack?: { from: HarnessId; reason: "notInstalled" | "hidden" | "noModels" };
};

/** The order a fallback walks, wrapping: the iOS mock's order. */
export const HARNESS_ORDER: readonly HarnessId[] = ["claude", "codex", "opencode", "pi"];

const isHarness = (value: string | null | undefined): value is HarnessId =>
  value != null && (HARNESS_ORDER as readonly string[]).includes(value);

/**
 * How a new chat starts on a machine, by the machine's one rule (D251, root D35).
 * Harness: the machine's default, the last used, then the first of `HARNESS_ORDER`; one that
 * isn't installed, is hidden on the machine or has no models falls to the next in `HARNESS_ORDER`.
 * Model: the machine's default, the last used, then the catalog's; a model the
 * catalog no longer offers falls to the next source. Each setting: the machine's default, the last
 * used, then the model's own; a value the model doesn't offer falls to the next source.
 */
export function resolveNewChat(
  inputs: NewChatInputs,
): { choice: NewChatChoice } | { choice: null; reason: "noUsableCli" } {
  const { defaults, lastUsed, pickerHidden, installed, catalog } = inputs;
  const unusable = (harness: HarnessId): NonNullable<NewChatChoice["fellBack"]>["reason"] | null => {
    if (!installed.includes(harness)) return "notInstalled";
    if (pickerHidden.includes(harness)) return "hidden";
    if (catalog(harness).models.length === 0) return "noModels";
    return null;
  };

  const wanted = [defaults.defaultHarness, lastUsed.harness].find(isHarness);
  const start = wanted ?? HARNESS_ORDER[0]!;
  const from = HARNESS_ORDER.indexOf(start);
  const harness = HARNESS_ORDER.map((_, step) => HARNESS_ORDER[(from + step) % HARNESS_ORDER.length]!).find(
    (candidate) => unusable(candidate) === null,
  );
  if (!harness) return { choice: null, reason: "noUsableCli" };

  const { models, defaultModelId } = catalog(harness);
  const offered = (id: string | null | undefined) => (id ? models.find((model) => model.id === id) : undefined);
  const model =
    offered(defaults.defaultModels?.[harness]) ??
    (lastUsed.harness === harness ? offered(lastUsed.model) : undefined) ??
    offered(defaultModelId) ??
    models[0]!;

  const sources = [defaults.defaultModelSettings?.[harness], lastUsed.settingsByHarness?.[harness]];
  const modelSettings: Record<string, string> = {};
  for (const setting of model.settings ?? []) {
    modelSettings[setting.id] =
      sources.map((source) => source?.[setting.id]).find((value) => offeredSettingValue(setting, value)) ?? setting.value;
  }

  const choice: NewChatChoice = { harness, model: model.id, modelSettings };
  if (wanted && harness !== wanted) choice.fellBack = { from: wanted, reason: unusable(wanted)! };
  return { choice };
}

/**
 * Whether new chats reuse the last used harness, model, settings and access (D251): the machine's
 * `models.defaults` names none of them.
 */
export function reusesLastUsed(defaults: ModelDefaults): boolean {
  return !defaults.defaultHarness && !defaults.runtimeMode
    && Object.keys(defaults.defaultModels ?? {}).length === 0
    && Object.keys(defaults.defaultModelSettings ?? {}).length === 0;
}

/** `models.defaults` that make new chats reuse the last used choices (D251). */
export function reuseLastUsedDefaults(): ModelDefaults {
  return { defaultModels: {}, defaultModelSettings: {} };
}

/** `models.defaults` that start every new chat with `choice` and `runtimeMode` (D251). */
export function fixedNewChatDefaults(
  choice: Pick<NewChatChoice, "harness" | "model" | "modelSettings">,
  runtimeMode: AccessMode,
): ModelDefaults {
  return {
    defaultHarness: choice.harness,
    defaultModels: { [choice.harness]: choice.model },
    defaultModelSettings: { [choice.harness]: { ...choice.modelSettings } },
    runtimeMode,
  };
}

/** The access a new chat starts with: the machine's default, else the last picked, else Supervised. */
export function newChatAccess(defaults: ModelDefaults, lastUsed: ModelsLastUsed): AccessMode {
  const known = (mode: ModelDefaults["runtimeMode"]): mode is AccessMode => mode != null && mode !== "unknown";
  return [defaults.runtimeMode, lastUsed.runtimeMode].find(known) ?? "supervised";
}
