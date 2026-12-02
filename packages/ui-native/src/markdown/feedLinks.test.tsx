import { act, fireEvent, render, screen } from '@testing-library/react-native';
import { Linking, StyleSheet, Text } from 'react-native';
import { createFeedLinkViewport, FeedLinkRow, FeedLinksProvider, FeedLinkMark, sentLinkContent, useSentLinkRuns } from './feedLinks';

const colors = { ink: '#000000', surface: '#ffffff', open: '#107444', merged: '#5e3587', closed: '#991b1b', draft: '#686868', running: '#373737' };
const openai = 'https://platform.openai.com/docs';
const unknown = 'https://openai.com.example.invalid/path';
const urls = [`See ${openai} and ${unknown}.`];

function Sent() {
  const [runs] = useSentLinkRuns(urls);
  return <Text>{sentLinkContent(runs, Text)}</Text>;
}

test('hostname aliases share the same bundled tile and a specific subdomain keeps its own mark', async () => {
  const urls = ['https://x.com', 'https://twitter.com', 'https://docs.google.com', 'https://google.com'];
  await render(<FeedLinksProvider active={false} call={jest.fn()} env="machine-a" cwd="/synthetic" colors={colors}>
    <Text>{urls.map(url => <FeedLinkMark key={url} url={url} />)}</Text>
  </FeedLinksProvider>);
  const tiles = screen.getAllByTestId('website-mark-x', { includeHiddenElements: true });
  const docs = screen.getByTestId('website-mark-googledocs', { includeHiddenElements: true });
  const google = screen.getByTestId('website-mark-google', { includeHiddenElements: true });
  expect(tiles).toHaveLength(2);
  const atlas = tiles[0].props.source;
  expect(atlas).toBeTruthy();
  expect([...tiles, docs, google].map(tile => tile.props.source)).toEqual(urls.map(() => atlas));
  expect(StyleSheet.flatten(tiles[0].props.style)).toEqual(StyleSheet.flatten(tiles[1].props.style));
  expect(StyleSheet.flatten(docs.props.style)).not.toEqual(StyleSheet.flatten(google.props.style));
});

test('sent metadata keeps each original destination and preserves unknown-site fallback on refusal', async () => {
  const call = jest.fn(async (_method, params: { url: string }) => {
    if (params.url === openai) return { title: 'API reference' };
    throw new Error('unavailable');
  });
  const open = jest.spyOn(Linking, 'openURL').mockResolvedValue(true);
  try {
    await render(<FeedLinksProvider active call={call as never} env="machine-a" cwd="/synthetic" colors={colors}><Sent /></FeedLinksProvider>);
    expect(await screen.findByText('API reference')).toBeOnTheScreen();
    expect(screen.getByTestId('website-mark-openai', { includeHiddenElements: true })).toBeOnTheScreen();
    expect(screen.getByTestId('website-mark-globe', { includeHiddenElements: true })).toBeOnTheScreen();
    await fireEvent.press(screen.getByRole('link', { name: openai }));
    await fireEvent.press(screen.getByRole('link', { name: unknown }));
    expect(open.mock.calls).toEqual([[openai], [unknown]]);
    expect(call.mock.calls.map(([method, params]) => [method, params])).toEqual([['links.preview', { url: openai }], ['links.preview', { url: unknown }]]);
  } finally { open.mockRestore(); }
});

test('work-item links share the machine read and only refresh while their row can be seen', async () => {
  jest.useFakeTimers();
  const viewport = createFeedLinkViewport();
  const pull = 'https://github.com/acme/app/pull/42';
  let state = 'pending';
  const call = jest.fn(async (method: string, _params: unknown, _options: unknown) =>
    method === 'inbox.item' ? { state: 'open', draft: false } : { checks: [{ state }, { state: 'fail' }] });
  const badge = (tone: string) => screen.queryAllByTestId(`github-status-${tone}`, { includeHiddenElements: true });
  try {
    await render(<FeedLinksProvider active call={call as never} env="remote" cwd="/remote/project" colors={colors}>
      <FeedLinkRow viewport={viewport} id="row"><Text><FeedLinkMark url={pull} /><FeedLinkMark url={`${pull}/checks`} /></Text></FeedLinkRow>
    </FeedLinksProvider>);
    expect(call).not.toHaveBeenCalled();
    await act(async () => viewport.show(['row']));
    expect(badge('running')).toHaveLength(2);
    expect(call).toHaveBeenCalledTimes(2);
    expect(call).toHaveBeenCalledWith('inbox.item', { provider: 'github', ref: { cwd: '/remote/project', kind: 'pr', repo: 'acme/app', number: 42 } }, expect.objectContaining({ env: 'remote' }));
    expect(call).toHaveBeenCalledWith('inbox.github.prChecks', { cwd: '/remote/project', repo: 'acme/app', number: 42 }, expect.objectContaining({ env: 'remote' }));
    await act(async () => viewport.show([]));
    state = 'pass';
    await act(async () => jest.advanceTimersByTime(60_000));
    expect(call).toHaveBeenCalledTimes(2);
    await act(async () => viewport.show(['row']));
    expect(badge('failed')).toHaveLength(2);
    await act(async () => jest.advanceTimersByTime(60_000));
    expect(call).toHaveBeenCalledTimes(4);
  } finally { jest.useRealTimers(); }
});
