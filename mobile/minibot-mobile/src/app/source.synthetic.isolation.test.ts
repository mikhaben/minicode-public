import { LogBox } from 'react-native';
import { fakeFileSystem } from '../../../../packages/platform-native/src/testing/fakeFileSystem';
import { notificationsFake } from '../testing/notifications';
import { createSyntheticRuntime } from './source.synthetic';

jest.mock('expo-file-system', () => jest.requireActual<typeof import('../../../../packages/platform-native/src/testing/fakeFileSystem')>('../../../../packages/platform-native/src/testing/fakeFileSystem').expoFileSystemModule);

const { document: DOCUMENT, cache: CACHE } = fakeFileSystem.roots;
const LIVE = 'live-owner-machine';
const liveSend = { v: 1, send: { commandId: 'owner-send', environmentId: LIVE, sessionId: 'owner-session', method: 'sessions.send', params: { text: 'Unsent owner message' }, queuedAt: 1, state: 'queued', seen: { status: 'idle', runId: null } } };
const planted: Record<string, string> = {
  [`${DOCUMENT}queued-sends/owner-send.json`]: JSON.stringify(liveSend),
  [`${DOCUMENT}queued-sends/malformed.json`]: '{ not json',
  [`${DOCUMENT}drafts.json`]: JSON.stringify({ v: 1, drafts: { [JSON.stringify([LIVE, 'owner-session'])]: { text: 'Owner draft' } } }),
  [`${CACHE}lists/0badc0de.json`]: JSON.stringify({ v: 2, environmentId: LIVE }),
  [`${CACHE}values/0badc0de.json`]: JSON.stringify({ v: 1, environmentId: LIVE, values: {} }),
};

beforeEach(() => {
  fakeFileSystem.reset();
  for (const [uri, text] of Object.entries(planted)) fakeFileSystem.writeText(uri, text);
  jest.useFakeTimers();
});
afterEach(() => { jest.clearAllTimers(); jest.useRealTimers(); });

const liveFiles = () => Object.fromEntries(fakeFileSystem.files().filter(uri => !uri.startsWith(`${CACHE}minibot-synthetic/`)).map(uri => [uri, fakeFileSystem.readText(uri)]));
const outsideSynthetic = () => fakeFileSystem.operations().filter(entry => ![entry.uri, entry.to ?? entry.uri].every(uri => uri.startsWith(`${CACHE}minibot-synthetic/`)));

test.each(['no-machines', 'populated'])('the %s synthetic source never reads, sweeps or rewrites the installed app\'s caches, drafts or queued sends', async verification => {
  const runtime = await createSyntheticRuntime(verification);
  const env = runtime.machineList.getSnapshot().machines[0]?.environmentId ?? 'minibot-synthetic';
  runtime.drafts.change({ environmentId: env, sessionId: 'synthetic-session' }, 'Synthetic draft');
  jest.advanceTimersByTime(10_000);
  runtime.dispose();
  expect(liveFiles()).toEqual(planted);
  expect(outsideSynthetic()).toEqual([]);
});

test('each synthetic runtime writes in its own folder and removes it on dispose, so a late flush never reaches the next case', async () => {
  const first = await createSyntheticRuntime('populated');
  const env = first.machineList.getSnapshot().machines[0]!.environmentId;
  first.drafts.change({ environmentId: env, sessionId: 'synthetic-session' }, 'First case draft');
  first.caches.flush();
  const second = await createSyntheticRuntime('populated');
  const folders = new Set(fakeFileSystem.files().filter(uri => uri.startsWith(`${CACHE}minibot-synthetic/`)).map(uri => uri.slice(`${CACHE}minibot-synthetic/`.length).split('/')[0]));
  first.dispose();
  expect(fakeFileSystem.files().some(uri => fakeFileSystem.readText(uri)?.includes('First case draft'))).toBe(false);
  expect(second.drafts.read({ environmentId: env, sessionId: 'synthetic-session' }).text).toBe('');
  second.dispose();
  expect(folders.size).toBeGreaterThan(0);
  expect(fakeFileSystem.files().filter(uri => uri.startsWith(`${CACHE}minibot-synthetic/`))).toEqual([]);
});

test('synthetic notifications never read the phone\'s permission or ask it for a push token', async () => {
  const asked = { permission: 0, token: 0 };
  Object.defineProperty(notificationsFake, 'permission', { configurable: true, get: () => { asked.permission++; return 'granted'; }, set() {} });
  Object.defineProperty(notificationsFake, 'token', { configurable: true, get: () => { asked.token++; return 'ExponentPushToken[real-phone]'; }, set() {} });
  try {
    const runtime = await createSyntheticRuntime('populated');
    for (let round = 0; round < 5; round++) { jest.advanceTimersByTime(1_000); await Promise.resolve(); }
    runtime.dispose();
  } finally {
    for (const key of ['permission', 'token'] as const) Object.defineProperty(notificationsFake, key, { configurable: true, writable: true, enumerable: true, value: undefined });
    notificationsFake.reset();
  }
  expect(asked).toEqual({ permission: 0, token: 0 });
});

test('development notifications stay hidden while any synthetic runtime lives and come back for the live source', async () => {
  const ignoreAll = jest.spyOn(LogBox, 'ignoreAllLogs');
  try {
    const first = await createSyntheticRuntime('home');
    const second = await createSyntheticRuntime('home');
    first.dispose();
    expect(ignoreAll.mock.calls).toEqual([[true]]);
    second.dispose();
    expect(ignoreAll.mock.calls).toEqual([[true], [false]]);
  } finally {
    ignoreAll.mockRestore();
  }
});
