import { createContext, Fragment, useContext, useEffect, useMemo, useState, useSyncExternalStore, type ComponentType, type ReactNode } from 'react';
import { Alert, AppState, Image, Linking, StyleSheet, View, type ImageRequireSource, type TextProps } from 'react-native';
import { Path, Svg } from 'react-native-svg';
import type { GithubChecks, InboxItem, LinkPreview, Methods } from '@minicode/protocol';
import { RADIUS } from '@minicode/theme';
import { linkRuns, OPENABLE } from './segments';
import websiteMarks from './websiteMarks.json';

declare const require: (path: './website-marks.png' | './website-globe.png') => ImageRequireSource;
const websiteMarkAtlas = require('./website-marks.png');
const websiteGlobe = require('./website-globe.png');

type LinkMethod = 'inbox.item' | 'inbox.github.prChecks' | 'links.preview';
type Call = <M extends LinkMethod>(method: M, params: Methods[M]['params'], options: { env: string; signal: AbortSignal }) => Promise<Methods[M]['result']>;
type Tone = 'open' | 'merged' | 'draft' | 'closed' | 'running' | 'failed';
type WorkItem = { kind: 'pr' | 'issue'; repo: string; number: number };
type Preview = LinkPreview & { tone?: Tone };
type Entry = { value?: Preview; reading: boolean; due: number; users: number; timer?: ReturnType<typeof setTimeout>; load: (signal: AbortSignal) => Promise<Preview> };

const REFRESH = 30_000;
const READS_AT_ONCE = 4;
const HTTP = /^https?:\/\/([^/?#]+)/i;
const WORK_ITEM = /^https?:\/\/github\.com\/([a-z0-9_.-]+\/[a-z0-9_.-]+)\/(pull|issues)\/(\d+)(?![a-z0-9_])/i;
const websites = new Map<string, { name: string; left: number; top: number }>();
const { cell: GLYPH, columns } = websiteMarks;
for (const [index, [aliases, name]] of (websiteMarks.marks as [string[], string][]).entries()) {
  const mark = { name, left: -(index % columns) * GLYPH, top: -Math.floor(index / columns) * GLYPH };
  for (const alias of aliases) websites.set(alias, mark);
}

function webHost(url: string) {
  const authority = HTTP.exec(url)?.[1];
  if (!authority || authority.includes('@')) return;
  if (authority.startsWith('[')) {
    const end = authority.indexOf(']');
    return end > 0 ? authority.slice(0, end + 1).toLowerCase() : undefined;
  }
  return authority.split(':')[0].toLowerCase().replace(/\.+$/, '') || undefined;
}

function website(url: string) {
  const host = webHost(url);
  if (!host) return;
  if (!/^[a-z0-9.-]+$/.test(host)) return;
  const labels = host.split('.');
  for (let at = 0; at < labels.length; at++) {
    const mark = websites.get(labels.slice(at).join('.'));
    if (mark) return mark;
  }
}

function workItem(url: string): WorkItem | undefined {
  const match = WORK_ITEM.exec(url);
  if (!match) return;
  const number = Number(match[3]);
  if (!Number.isSafeInteger(number) || number < 1) return;
  return { kind: match[2].toLowerCase() === 'pull' ? 'pr' : 'issue', repo: match[1], number };
}

function toneOf(kind: WorkItem['kind'], item: InboxItem, checks?: GithubChecks): Tone | undefined {
  if (item.state === 'merged') return kind === 'pr' ? 'merged' : undefined;
  if (item.state === 'closed') return kind === 'pr' ? 'closed' : item.stateReason === 'not_planned' ? 'draft' : 'merged';
  if (item.state !== 'open') return;
  if (kind === 'issue') return 'open';
  if (checks?.checks.some(check => check.state === 'pending')) return 'running';
  if (checks?.checks.some(check => check.state === 'fail')) return 'failed';
  return item.draft ? 'draft' : 'open';
}

function createFeedLinks(call: Call, env: string, cwd: string) {
  const entries = new Map<string, Entry>();
  const listeners = new Set<() => void>();
  let controller: AbortController | undefined;
  let reading = 0;
  function schedule(entry: Entry) {
    clearTimeout(entry.timer);
    if (controller && entry.users && !entry.reading && Number.isFinite(entry.due) && entry.due > Date.now()) {
      entry.timer = setTimeout(pump, entry.due - Date.now());
    }
  }
  function pump() {
    if (!controller) return;
    for (const entry of entries.values()) {
      if (reading === READS_AT_ONCE) break;
      if (!entry.users || entry.reading || entry.due > Date.now()) continue;
      const owner = controller;
      const { signal } = owner;
      entry.reading = true;
      reading++;
      void entry.load(signal).then(value => {
        if (controller === owner) entry.value = value;
      }, () => {}).finally(() => {
        if (controller !== owner) return;
        reading--;
        entry.reading = false;
        entry.due = entry.value?.tone === 'running' ? Date.now() + REFRESH : Infinity;
        schedule(entry);
        for (const listener of listeners) listener();
        pump();
      });
    }
  }
  function key(url: string, item = workItem(url)) {
    return item ? `github:${item.repo.toLowerCase()}:${item.kind}:${item.number}` : url;
  }
  return {
    start() {
      controller = new AbortController();
      for (const entry of entries.values()) schedule(entry);
      pump();
      return () => {
        controller?.abort();
        controller = undefined;
        reading = 0;
        for (const entry of entries.values()) {
          clearTimeout(entry.timer);
          entry.reading = false;
        }
      };
    },
    get(url: string) { return entries.get(key(url))?.value; },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    watch(url: string, sent: boolean) {
      const item = workItem(url);
      if (!item && (!sent || !webHost(url))) return () => {};
      const id = key(url, item);
      let entry = entries.get(id);
      if (!entry) {
        const load = async (signal: AbortSignal): Promise<Preview> => {
          const options = { env, signal };
          if (!item) return call('links.preview', { url }, options);
          const result = await call('inbox.item', { provider: 'github', ref: { cwd, ...item } }, options);
          const checks = item.kind === 'pr' && result.state === 'open'
            ? await call('inbox.github.prChecks', { cwd, repo: item.repo, number: item.number }, options).catch(() => undefined)
            : undefined;
          return { tone: toneOf(item.kind, result, checks) };
        };
        entry = { reading: false, due: 0, users: 0, load };
        entries.set(id, entry);
      }
      entry.users++;
      schedule(entry);
      pump();
      return () => {
        entry.users--;
        schedule(entry);
      };
    },
  };
}

export type FeedLinkColors = { ink: string; surface: string; open: string; merged: string; closed: string; draft: string; running: string };
const FeedLinks = createContext<{ reads: ReturnType<typeof createFeedLinks>; colors: FeedLinkColors; cwd: string } | undefined>(undefined);
const foreground = () => AppState.currentState !== 'background';
const subscribeForeground = (listener: () => void) => {
  const subscription = AppState.addEventListener('change', listener);
  return () => subscription.remove();
};

type FeedLinksOptions = { call: Call; env: string; cwd: string; fileCwd?: string; active: boolean; colors: FeedLinkColors; sessionId?: string };

export function useFeedLinkScope({ call, env, cwd, fileCwd = cwd, active, colors, sessionId }: FeedLinksOptions) {
  const reads = useMemo(() => createFeedLinks(call, env, cwd), [call, env, cwd, sessionId]);
  const value = useMemo(() => ({ reads, colors, cwd: fileCwd }), [reads, colors, fileCwd]);
  const inForeground = useSyncExternalStore(subscribeForeground, foreground);
  useEffect(() => active && inForeground ? reads.start() : undefined, [reads, active, inForeground]);
  return value;
}

export const FeedLinkScope = FeedLinks.Provider;

export function FeedLinksProvider({ children, ...options }: FeedLinksOptions & { children: ReactNode }) {
  const value = useFeedLinkScope(options);
  return <FeedLinkScope value={value}>{children}</FeedLinkScope>;
}

type Visibility = { subscribe(listener: () => void): () => void; get(): boolean };
const Visible = createContext<Visibility | undefined>(undefined);
export const FeedLinkVisibility = Visible.Provider;
const fixedVisibility = () => true;

const NO_LINKS = () => () => {};
const NO_PREVIEWS: readonly (Preview | undefined)[] = [];

export function createFeedLinkViewport() {
  let visible: ReadonlySet<string> = new Set();
  const listeners = new Set<() => void>();
  return {
    show(next: readonly string[]) {
      if (next.length === visible.size && next.every(id => visible.has(id))) return;
      visible = new Set(next);
      for (const listener of listeners) listener();
    },
    row(id: string): Visibility {
      return {
        subscribe(listener) { listeners.add(listener); return () => { listeners.delete(listener); }; },
        get: () => visible.has(id),
      };
    },
  };
}

export function FeedLinkRow({ viewport, id, children }: { viewport: ReturnType<typeof createFeedLinkViewport>; id: string; children: ReactNode }) {
  const visibility = useMemo(() => viewport.row(id), [viewport, id]);
  return <Visible.Provider value={visibility}>{children}</Visible.Provider>;
}

function useFeedLinkVisible(enabled: boolean) {
  const visibility = useContext(Visible);
  return useSyncExternalStore(enabled ? visibility?.subscribe ?? NO_LINKS : NO_LINKS, enabled ? visibility?.get ?? fixedVisibility : fixedVisibility);
}

export function useFeedLinkAppearance() { return useContext(FeedLinks); }

export function useSentLinkRuns(texts: readonly string[]) {
  const feed = useContext(FeedLinks);
  const runs = useMemo(() => texts.map(linkRuns), [texts]);
  const urls = useMemo(() => runs.flatMap(parts => parts.flatMap(part => part.url ? [part.url] : [])), [runs]);
  const visible = useFeedLinkVisible(urls.length > 0);
  const reads = feed?.reads;
  const snapshot = useMemo(() => {
    let current = NO_PREVIEWS;
    return () => {
      if (!reads || !urls.length) return NO_PREVIEWS;
      const next = urls.map(url => reads.get(url));
      if (current.length !== next.length || next.some((value, index) => value !== current[index])) current = next;
      return current;
    };
  }, [urls, reads]);
  const previews = useSyncExternalStore(urls.length ? reads?.subscribe ?? NO_LINKS : NO_LINKS, snapshot);
  useEffect(() => {
    if (!reads) return;
    const releases = urls.filter(url => visible || !workItem(url)).map(url => reads.watch(url, true));
    return () => { for (const release of releases) release(); };
  }, [urls, reads, visible]);
  let at = 0;
  return runs.map(parts => parts.map((run): SentLinkRun => {
    if (!run.url) return run;
    const preview = previews[at++];
    if (!feed || !HTTP.test(run.url)) return run;
    const item = workItem(run.url);
    const host = webHost(run.url)?.replace(/^www\./i, '');
    return { ...run, title: item ? `${item.kind === 'pr' ? 'PR' : 'Issue'} #${item.number}` : preview?.title?.trim() || host, favicon: preview?.faviconDataUrl };
  }));
}

type SentLinkRun = { text: string; title?: string; url?: string; favicon?: string | null };

export function sentLinkContent(runs: readonly SentLinkRun[], Text: ComponentType<TextProps>, style?: TextProps['style'], ink?: string) {
  return runs.map(({ text, title, url, favicon }, index) => url
    ? <Fragment key={index}><FeedLinkMark url={url} favicon={favicon} ink={ink} sent /><Text accessibilityRole="link" accessibilityLabel={text} style={style} onPress={feedLinkPress(url)}>{title ?? text}</Text></Fragment>
    : text);
}

export function feedLinkPress(url: string) {
  return OPENABLE.test(url) ? () => { void Linking.openURL(url).catch(() => Alert.alert('Couldn’t open link')); } : undefined;
}

const SAFE_FAVICON = /^data:image\/(?:png|jpeg|gif|webp);base64,/i;
const styles = StyleSheet.create({
  mark: { width: GLYPH + 3, height: GLYPH, position: 'relative' },
  shape: { width: GLYPH, height: GLYPH },
  globe: { width: websiteMarks.globeWidth, height: GLYPH },
  clip: { overflow: 'hidden' },
  atlas: { width: columns * GLYPH, height: columns * GLYPH, position: 'absolute' },
  badge: { position: 'absolute', width: 7, height: 7, borderRadius: RADIUS.native.xs, borderWidth: 1, right: 1, bottom: 0 },
});

function globeMark(ink: string) {
  return <Image source={websiteGlobe} style={[styles.globe, { tintColor: ink }]} fadeDuration={0}
    accessible={false} importantForAccessibility="no-hide-descendants" testID="website-mark-globe" />;
}

export function replyLinkMark(url: string, file: boolean, ink?: string) {
  if (!ink || (!file && !HTTP.test(url))) return null;
  return !file && !workItem(url) && !website(url) ? globeMark(ink) : <FeedLinkMark url={url} file={file} ink={ink} />;
}

export function FeedLinkMark({ url, sent, favicon, file, ink }: { url: string; sent?: boolean; favicon?: string | null; file?: boolean; ink?: string }) {
  const feed = useContext(FeedLinks);
  const reads = feed?.reads;
  const isWorkItem = !file && !!workItem(url);
  const visible = useFeedLinkVisible(isWorkItem);
  const [failedFavicon, setFailedFavicon] = useState<string>();
  const preview = useSyncExternalStore(isWorkItem ? reads?.subscribe ?? NO_LINKS : NO_LINKS, () => isWorkItem ? reads?.get(url) : undefined);
  useEffect(() => visible && isWorkItem && reads && !sent ? reads.watch(url, false) : undefined, [visible, isWorkItem, reads, url, sent]);
  if (!feed || (!file && !HTTP.test(url))) return null;
  const { colors } = feed;
  const mark = !file && website(url);
  const tone = preview?.tone;
  const badgeColor = tone && colors[tone === 'failed' ? 'closed' : tone];
  const markInk = ink ?? colors.ink;
  const image = !mark && favicon && SAFE_FAVICON.test(favicon) && failedFavicon !== favicon ? favicon : undefined;
  if (!mark && !image && !file) return globeMark(markInk);
  return <View style={styles.mark} collapsable={false} pointerEvents="none" accessible={false} importantForAccessibility="no-hide-descendants">
    {mark ? <View style={[styles.shape, styles.clip]}>
      <Image source={websiteMarkAtlas} fadeDuration={0} style={[styles.atlas, { left: mark.left, top: mark.top, tintColor: markInk }]} testID={`website-mark-${mark.name}`} />
    </View>
      : image ? <Image source={{ uri: image }} style={styles.shape} onError={() => setFailedFavicon(image)} testID="website-mark-favicon" />
      : <Svg width={GLYPH} height={GLYPH} viewBox="0 0 24 24" fill="none" stroke={markInk} strokeWidth={2} testID="website-mark-file">
        <Path d="M3 19V6a1 1 0 0 1 1-1h5l2 2h9a1 1 0 0 1 1 1v11H3m10-4 3-3-3-3m3 3h-5" />
      </Svg>}
    {badgeColor && <View testID={`github-status-${tone}`} style={[styles.badge, { borderColor: colors.surface, backgroundColor: badgeColor }]} />}
  </View>;
}
