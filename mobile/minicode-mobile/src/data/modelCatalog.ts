import { useEffect, useSyncExternalStore } from 'react';
import { valueKey } from '@minicode/client';
import { createModelCatalogStore, HARNESSES, type HarnessId, type ModelCatalogState } from '@minicode/core';
import type { HostModelCatalog, HostProject } from '@minicode/protocol';
import type { LoadState } from '../app/types';
import { machineStatus, machineSubscribe, onMachineStatus } from '../app/hostRuntime';
import { machineAccess, machineCaches } from './clientRuntime';
import { useConnection, type MachineKey } from './machines';

const catalogParams = (projectId: string | undefined, harness: HarnessId) => ({ projectId, harnesses: [harness] });
export const modelCatalogs = createModelCatalogStore(
  (env, projectId, harness) => machineAccess.callCached('models.list', catalogParams(projectId, harness), env ?? '', () => {}),
  (env, projectId, harness) => machineCaches.values.read<HostModelCatalog>(env ?? '', valueKey('models.list', catalogParams(projectId, harness))),
);

function scopeFor(machine: MachineKey, projectId?: string) {
  const scope = modelCatalogs.scope(machine, projectId);
  modelCatalogs.attach(machine, machineSubscribe, changed => {
    changed(machineStatus(machine).kind === 'open');
    return onMachineStatus(machine, status => changed(status.kind === 'open'));
  });
  return scope;
}

export async function readProjectCatalog(machine: MachineKey, projectId?: string): Promise<HostModelCatalog> {
  const scope = scopeFor(machine, projectId);
  await scope.load();
  const state = scope.getSnapshot();
  if (!Object.keys(state.catalog.models).length && Object.keys(state.catalog.errors).length)
    throw new Error(Object.values(state.catalog.errors).join('\n'));
  return state.catalog;
}

export function forgetProjectCatalogs(machine?: MachineKey) {
  if (machine === undefined) modelCatalogs.forgetAll();
  else modelCatalogs.forget(machine);
}

function loadState(state: ModelCatalogState): LoadState<HostModelCatalog> {
  const data = Object.keys(state.catalog.models).length ? state.catalog : undefined;
  const errors = Object.values(state.catalog.errors);
  if (errors.length) return { kind: 'error', message: [...new Set(errors)].join('\n'), previous: data };
  return data ? { kind: 'ready', data } : { kind: 'loading' };
}

export function useModelCatalog(env: MachineKey, projectId?: string, load = true): { state: LoadState<HostModelCatalog>; reload: () => void } {
  const status = useConnection(env)?.status;
  const scope = modelCatalogs.scope(env, projectId);
  const snapshot = useSyncExternalStore(scope.subscribe, scope.getSnapshot);
  useEffect(() => { if (load) void scopeFor(env, projectId).load(); }, [env, projectId, load, scope]);
  const state = loadState(snapshot);
  const shown: LoadState<HostModelCatalog> = state.kind === 'loading' && (status?.kind === 'failed' || status?.kind === 'reconnecting')
    ? { kind: 'error', message: status.kind === 'failed' ? status.message : status.lastError.message }
    : state;
  return { state: shown, reload: () => {
    const failed = HARNESSES.filter(id => scope.getSnapshot().providers[id].kind === 'failed');
    void scope.load(failed.length ? failed : HARNESSES, true);
  } };
}

export function useWarmProjectCatalogs(projects: readonly { machine: MachineKey; project: HostProject }[]) {
  const wanted = JSON.stringify(projects.map(entry => [entry.machine, entry.project.id]));
  useEffect(() => {
    for (const [machine, id] of JSON.parse(wanted) as [MachineKey, string][]) void scopeFor(machine, id).load();
  }, [wanted]);
}
