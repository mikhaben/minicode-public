import { useEffect, useMemo, useState } from 'react';
import { cachedSubscribe, valueKey } from '@minicode/client';
import { createModelCatalogStore, type HarnessId, type ModelCatalogState } from '@minicode/core';
import { agentOptions, type AgentOptions } from '@minicode/minibot';
import type { HostModelCatalog, Settings, SettingsState } from '@minicode/protocol';
import { useRuntime } from './runtime';

export type MachineAgents = Extract<AgentOptions, { kind: 'ready' }>;

/** The agents a machine offers and its new-chat default (root D13, D35); undefined until its catalog and settings are read. */
export function useMachineAgents(environmentId: string | null): MachineAgents | undefined {
  const runtime = useRuntime();
  const store = useMemo(() => {
    const params = (projectId: string | undefined, harness: HarnessId) => ({ projectId, harnesses: [harness] });
    const { machines } = runtime;
    return createModelCatalogStore(
      (env, projectId, harness) => machines.callCached ? machines.callCached('models.list', params(projectId, harness), env ?? '', () => {}) : runtime.host.call('models.list', params(projectId, harness), { env }),
      (env, projectId, harness) => runtime.caches?.values.read<HostModelCatalog>(env ?? '', valueKey('models.list', params(projectId, harness))),
    );
  }, [runtime]);
  const [catalog, setCatalog] = useState<{ env: string; value: ModelCatalogState }>();
  const [settings, setSettings] = useState<{ env: string; value: Settings }>();
  useEffect(() => {
    if (!environmentId) return;
    const { machines } = runtime;
    store.attach(environmentId, (topic, params, handlers, env) => machines.subscribe(topic, params, handlers, env ?? environmentId), changed => {
      changed(machines.status(environmentId).kind === 'open');
      return machines.subscribeStatus(environmentId, status => changed(status.kind === 'open'));
    });
    const scope = store.scope(environmentId), read = () => setCatalog({ env: environmentId, value: scope.getSnapshot() });
    const stop = scope.subscribe(read);
    read(); void scope.load();
    const apply = (state: SettingsState) => setSettings({ env: environmentId, value: state.settings });
    const subscription = cachedSubscribe(machines)('settings', {}, { snapshot: apply, event: apply, saved: apply }, environmentId);
    return () => { stop(); subscription.close(); store.forget(environmentId); };
  }, [runtime, store, environmentId]);
  return useMemo(() => {
    if (!environmentId || catalog?.env !== environmentId || settings?.env !== environmentId || (catalog.value.kind !== 'ready' && catalog.value.savedAt === undefined)) return undefined;
    return agentOptions(settings.value, catalog.value.catalog);
  }, [environmentId, catalog, settings]);
}
