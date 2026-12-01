import { act, fireEvent, render, screen } from '@testing-library/react-native';
import * as Clipboard from 'expo-clipboard';
import * as SecureStore from 'expo-secure-store';
import { backgroundTasks } from '../testing/backgroundTasks';
import { fakeFileSystem } from '../testing/fakeFileSystem';
import { notificationsFake } from '../testing/notifications';
import { CACHE, clearSampleEnvironment, DOCUMENT, LIVE_FILES, liveFiles, outsideSample, plant, PRIOR_SAMPLE_RUN, SAMPLE, sampleEnvironment } from '../testing/sampleSource';
import { widgetStorage } from '../testing/widgetStorage';

jest.mock('./sampleSourceLoader', () => ({ loadSampleSource: async () => jest.requireActual('./source.synthetic') }));

const secretStoreCalls = () => [SecureStore.getItemAsync, SecureStore.setItemAsync, SecureStore.deleteItemAsync].map(fn => jest.mocked(fn).mock.calls.length);
const asked = { permission: 0, token: 0 };
beforeEach(() => {
  jest.useFakeTimers();
  Object.defineProperty(notificationsFake, 'permission', { configurable: true, get: () => { asked.permission++; return 'granted'; }, set() {} });
  Object.defineProperty(notificationsFake, 'token', { configurable: true, get: () => { asked.token++; return 'ExponentPushToken[owner-phone]'; }, set() {} });
});
afterEach(() => {
  jest.clearAllTimers(); jest.useRealTimers(); clearSampleEnvironment();
  for (const key of ['permission', 'token'] as const) Object.defineProperty(notificationsFake, key, { configurable: true, writable: true, enumerable: true, value: undefined });
});

// Defects: a sample run reads the Keychain or the installed app's prefs, sweeps its drafts and
// queued sends, prunes its picker copies, asks for a push token or writes widgets; a boot keeps
// the previous run's sample state; a widget task iOS delivers reads real credentials; Pair sends a
// code to a real machine.
test('sample data boots the real app on its own folder and memory tokens, starts from the fixtures and refuses widget tasks and pairing', async () => {
  plant(fakeFileSystem, { ...LIVE_FILES, ...PRIOR_SAMPLE_RUN });
  sampleEnvironment();
  const { defineWidgetTasks, WIDGET_REFRESH_TASK } = jest.requireActual<typeof import('../widgets/background')>('../widgets/background');
  const App = jest.requireActual<typeof import('../../App')>('../../App').default;
  const { nativeClient } = jest.requireActual<typeof import('../data/clientRuntime')>('../data/clientRuntime');
  const { savedMachines } = jest.requireActual<typeof import('../data/machineList')>('../data/machineList');
  const { prefsSnapshot, updatePrefs } = jest.requireActual<typeof import('../data/prefs')>('../data/prefs');
  const { navigationRef } = jest.requireActual<typeof import('./AppNavigator')>('./AppNavigator');
  defineWidgetTasks();
  const view = await render(<App />);
  expect(await screen.findByRole('button', { name: /^Harden token refresh, / })).toBeOnTheScreen();

  expect(fakeFileSystem.operations().filter(entry => entry.uri.startsWith(`${SAMPLE}documents/queued-sends/prior`) && entry.op !== 'delete')).toEqual([]);
  expect(nativeClient.queuedSends?.getSnapshot()).toEqual([]);
  expect(prefsSnapshot().prefs.homeView).toBe('projects');
  expect(savedMachines().map(machine => [machine.environmentId, machine.name, machine.state])).toEqual([['minicode-sample', 'Sample Mac', 'paired']]);
  await act(async () => { updatePrefs({ homeView: 'priority' }); });
  expect(fakeFileSystem.files().filter(uri => uri.startsWith(`${SAMPLE}documents/prefs-`))).not.toEqual([]);

  const warn = jest.spyOn(console, 'warn').mockImplementation(() => {});
  await expect(backgroundTasks.defined.get(WIDGET_REFRESH_TASK)!()).resolves.toBe(1);
  expect(warn).toHaveBeenCalledWith('widget refresh (task): idle');
  warn.mockRestore();
  await act(async () => { (navigationRef.navigate as (name: string, params: object) => void)('Pair', { mode: 'add' }); });
  await act(async () => { jest.advanceTimersByTime(1_000); });
  jest.mocked(Clipboard.getStringAsync).mockResolvedValueOnce('https://owner.example/pair-public#code=abc');
  await fireEvent.press(screen.getByRole('button', { name: 'Paste' }));
  await fireEvent.press(screen.getByRole('button', { name: 'Continue' }));
  await fireEvent.press(screen.getByRole('button', { name: 'Pair' }));
  expect(screen.getByText(/^Pairing is off while the app shows sample data/)).toBeOnTheScreen();
  view.unmount();

  expect(liveFiles(fakeFileSystem)).toEqual(LIVE_FILES);
  expect(outsideSample(fakeFileSystem)).toEqual([]);
  expect(secretStoreCalls()).toEqual([0, 0, 0]);
  expect(asked).toEqual({ permission: 0, token: 0 });
  expect([widgetStorage.values.size, widgetStorage.reloads, backgroundTasks.registered.size]).toEqual([0, 0, 0]);
});

// Defect: a release build started from a sample-data Metro shows sample data or keeps tokens in memory.
test('a release build ignores the sample source and keeps the live roots and Keychain', () => {
  sampleEnvironment();
  const dev = __DEV__;
  (globalThis as { __DEV__: boolean }).__DEV__ = false;
  try {
    jest.isolateModules(() => {
      const { SYNTHETIC_CASE, storageRoot } = jest.requireActual<typeof import('./sourceMode')>('./sourceMode');
      const { secureStorage } = jest.requireActual<typeof import('../data/pairedHosts')>('../data/pairedHosts');
      const { loadSampleSource } = jest.requireActual<typeof import('./sampleSourceLoader')>('./sampleSourceLoader');
      expect(SYNTHETIC_CASE).toBeUndefined();
      expect(loadSampleSource).toBeUndefined();
      expect([storageRoot('cache').uri, storageRoot('document').uri]).toEqual([CACHE, DOCUMENT]);
      expect(secureStorage.getItemAsync).toBe(jest.requireMock<typeof SecureStore>('expo-secure-store').getItemAsync);
    });
  } finally { (globalThis as { __DEV__: boolean }).__DEV__ = dev; }
  expect(fakeFileSystem.files().some(uri => uri.startsWith(SAMPLE))).toBe(false);
});
