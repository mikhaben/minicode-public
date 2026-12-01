import { useCallback, useMemo } from 'react';
import { HARNESSES, newChatAccess, readBackendSetting, resolveNewChat, type AccessMode, type HarnessId, type NewChatChoice } from '@minicode/core';
import type { HostModelCatalog } from '@minicode/protocol';
import type { MachineKey } from './machines';
import { useBackendSetting } from './settings';

const isHarness = (value: string): value is HarnessId => (HARNESSES as readonly string[]).includes(value);

/** The CLIs a machine's catalog says are installed: listed with models, with no error for them. */
export function installedHarnesses(catalog: HostModelCatalog): HarnessId[] {
  return HARNESSES.filter(harness => !catalog.errors[harness] && (catalog.models[harness]?.length ?? 0) > 0);
}

/**
 * How a new chat on `machine` starts (root D13 and D35): core `resolveNewChat` over that machine's
 * `models.defaults`, `models.lastUsed`, `models.pickerHidden`, its installed CLIs and `catalog`,
 * the project's or the machine's home. `null` when no CLI there can start one.
 */
export function useNewChat(machine: MachineKey, catalog: HostModelCatalog | undefined): NewChatChoice | null | undefined {
  const [defaults] = useBackendSetting('models.defaults', machine);
  const [lastUsed] = useBackendSetting('models.lastUsed', machine);
  const [pickerHidden] = useBackendSetting('models.pickerHidden', machine);
  return useMemo(() => {
    if (!catalog) return undefined;
    return resolveNewChat({
      defaults, lastUsed,
      pickerHidden: pickerHidden.filter(isHarness),
      installed: installedHarnesses(catalog),
      catalog: harness => ({ models: catalog.models[harness] ?? [] }),
    }).choice;
  }, [catalog, defaults, lastUsed, pickerHidden]);
}

export type ModelPick = { harness: string; model: string; modelSettings: Record<string, string> };

/**
 * Records a model or effort pick in `models.lastUsed` of the machine the session runs on, so that
 * machine's next new chat starts with it (root D13); `models.defaults` is never touched.
 */
export function useLastUsedPick(machine: MachineKey): (pick: ModelPick) => void {
  const [, save] = useBackendSetting('models.lastUsed', machine);
  return useCallback((pick: ModelPick) => {
    const previous = readBackendSetting('models.lastUsed', machine);
    save({
      ...(previous.runtimeMode ? { runtimeMode: previous.runtimeMode } : {}),
      harness: pick.harness, model: pick.model, settingsByHarness: { ...previous.settingsByHarness, [pick.harness]: pick.modelSettings },
    });
  }, [machine, save]);
}

/** The access a new chat on `machine` starts with: its New chats access, else the last picked (D251). */
export function useNewChatAccess(machine: MachineKey): AccessMode {
  const [defaults] = useBackendSetting('models.defaults', machine);
  const [lastUsed] = useBackendSetting('models.lastUsed', machine);
  return newChatAccess(defaults, lastUsed);
}

/** Records an access pick in `models.lastUsed` of the machine, which new chats there reuse (D251). */
export function useLastAccessPick(machine: MachineKey): (mode: AccessMode) => void {
  const [, save] = useBackendSetting('models.lastUsed', machine);
  return useCallback((runtimeMode: AccessMode) => save({ ...readBackendSetting('models.lastUsed', machine), runtimeMode }), [machine, save]);
}
