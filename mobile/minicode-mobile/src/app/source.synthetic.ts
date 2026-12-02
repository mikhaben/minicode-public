import type { HostDataSource } from '@minicode/host';
import type { Connector } from '@minicode/host/connector';
import { createMockHost, createRealScheduler, parseScenario } from '@minicode/host/mock';
import type { NativeConnectionOptions } from '@minicode/platform-native';
import { LogBox } from 'react-native';
import { saveToken } from '../data/pairedHosts';
import { loadPrefsSync, prefsSnapshot, updatePrefs } from '../data/prefs';
import { SYNTHETIC_CASE } from './sourceMode';

export const SAMPLE_MACHINE = { environmentId: 'minicode-sample', name: 'Sample Mac', baseUrl: 'https://sample.invalid' } as const;
const SAMPLE_DEVICE = { deviceId: 'sample-iphone', deviceToken: 'sample-token' } as const;

export function mockConnector(source: HostDataSource): Connector {
  return Object.assign(Object.create(source) as HostDataSource, { reconnect() {}, wake() {}, suspend() {}, lastHeard: () => undefined, setOnline() {}, close() {}, uncertainCommands: () => [], adoptUncertain() {}, discard() {} });
}

export async function startSampleSource(): Promise<NonNullable<NativeConnectionOptions['connect']>> {
  if (!__DEV__ || SYNTHETIC_CASE === undefined) throw new Error('Sample data needs a development Metro started with EXPO_PUBLIC_MINICODE_SOURCE=host-mock');
  const scenario = parseScenario(SYNTHETIC_CASE);
  LogBox.ignoreAllLogs(true);
  const source = createMockHost({ scenario, scheduler: createRealScheduler(), environmentId: SAMPLE_MACHINE.environmentId, app: 'minicode', clientKind: 'mobile', deviceId: SAMPLE_DEVICE.deviceId });
  await source.call('backend.identity.set', { name: SAMPLE_MACHINE.name });
  loadPrefsSync();
  const machine = { environmentId: SAMPLE_MACHINE.environmentId, baseUrl: SAMPLE_MACHINE.baseUrl, name: SAMPLE_MACHINE.name, state: 'paired' as const, history: [] };
  if (!updatePrefs({ machines: [machine] })) throw new Error(prefsSnapshot().error ?? 'the sample machine list was not saved');
  await saveToken(SAMPLE_MACHINE.environmentId, SAMPLE_DEVICE);
  return credential => {
    if (credential.environmentId !== SAMPLE_MACHINE.environmentId) throw new Error(`Sample data has no machine ${credential.environmentId}`);
    return mockConnector(source);
  };
}
