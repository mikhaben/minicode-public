import type { FakeFsEntry, fakeFileSystem } from './fakeFileSystem';

export const DOCUMENT = 'file:///fake/Documents/';
export const CACHE = 'file:///fake/Library/Caches/';
export const SAMPLE = `${CACHE}minicode-synthetic/`;
const LIVE_MACHINE = 'owner-machine';
const liveSend = { v: 1, send: { commandId: 'owner-send', environmentId: LIVE_MACHINE, sessionId: 'owner-session', method: 'sessions.send', params: { text: 'Unsent owner message' }, queuedAt: 1, state: 'queued', seen: { status: 'idle', runId: null } } };

export const LIVE_FILES: Record<string, string> = {
  [`${DOCUMENT}prefs-a.json`]: JSON.stringify({ v: 1, seq: 4, homeView: 'priority', machines: [{ environmentId: LIVE_MACHINE, baseUrl: 'https://owner.test', name: 'Owner Mac', state: 'paired', history: [] }] }),
  [`${DOCUMENT}drafts.json`]: JSON.stringify({ v: 1, drafts: { [`${LIVE_MACHINE}:owner-session`]: { text: 'Owner draft' } } }),
  [`${DOCUMENT}queued-sends/owner-send.json`]: JSON.stringify(liveSend),
  [`${DOCUMENT}queued-sends/malformed.json`]: '{ torn',
  [`${CACHE}transcripts/index.json`]: '{"v":2,"entries":[]}',
  [`${CACHE}blobs/0badc0de/image`]: 'owner image',
  [`${CACHE}project-logos/0badc0de/logo`]: 'owner logo',
  [`${CACHE}lists/0badc0de.json`]: '{"v":2}',
  [`${CACHE}DocumentPicker/0F0F0F0F-0F0F-0F0F-0F0F-0F0F0F0F0F0F.pdf`]: 'owner pick',
};
export const PRIOR_SAMPLE_RUN: Record<string, string> = {
  [`${SAMPLE}documents/queued-sends/prior.json`]: JSON.stringify({ v: 1, send: { ...liveSend.send, commandId: 'prior', environmentId: 'minicode-sample' } }),
  [`${SAMPLE}documents/prefs-a.json`]: JSON.stringify({ v: 1, seq: 9, homeView: 'priority', machines: [] }),
};

type FakeFs = typeof fakeFileSystem;
export function plant(fs: FakeFs, files: Record<string, string>) { for (const [uri, text] of Object.entries(files)) fs.writeText(uri, text); }
export const liveFiles = (fs: FakeFs) => Object.fromEntries(fs.files().filter(uri => !uri.startsWith(SAMPLE)).map(uri => [uri, fs.readText(uri)]));
export const outsideSample = (fs: FakeFs) => fs.operations().filter((entry: FakeFsEntry) => ![entry.uri, entry.to ?? entry.uri].every(uri => uri.startsWith(SAMPLE)));

export function sampleEnvironment(sampleCase?: string) {
  process.env.EXPO_PUBLIC_MINICODE_SOURCE = 'host-mock';
  if (sampleCase === undefined) delete process.env.EXPO_PUBLIC_MINICODE_CASE; else process.env.EXPO_PUBLIC_MINICODE_CASE = sampleCase;
}
export function clearSampleEnvironment() {
  delete process.env.EXPO_PUBLIC_MINICODE_SOURCE;
  delete process.env.EXPO_PUBLIC_MINICODE_CASE;
}
