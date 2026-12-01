import { fireEvent, render, screen } from '@testing-library/react-native';
import type { HostDataSource, SubscriptionHandlers, TopicParams } from '@minicode/host';
import { createManualScheduler, createMockHost } from '@minicode/host/mock';
import { disposeMachineData } from '../data/sourceData';
import { ChatHarness, DEMO } from '../testing/chat';
import { settle } from '../testing/home';
import { serveDemo } from '../testing/machines';
import { ContextSheet } from './ContextSheet';


/** The agents world, every session reporting its context so the sheet has a Compact to offer or hide. */
function world() {
  const scheduler = createManualScheduler();
  const source = createMockHost({ scenario: 'agents', scheduler });
  serveDemo(Object.assign(Object.create(source) as HostDataSource, {
    subscribe: ((topic, params, handlers, options) => {
      if (topic !== 'session') return source.subscribe(topic, params, handlers, options);
      const session = handlers as SubscriptionHandlers<'session'>;
      return source.subscribe('session', params as TopicParams<'session'>, {
        ...session,
        snapshot: (sync, cursor) => session.snapshot(sync.kind === 'snapshot' ? { ...sync, value: { ...sync.value, session: { ...sync.value.session, context: { used: 42000, window: 200000 } } } } : sync, cursor),
      }, options);
    }) as HostDataSource['subscribe'],
  }));
  return scheduler;
}
async function show(sessionId: string, onOpenSession: (sessionId: string, projectId: string) => void = () => {}) {
  const scheduler = world();
  await render(<ChatHarness sessionId={sessionId} projectId="project-atlas">
    <ContextSheet machineKey={DEMO} sessionId={sessionId} projectId="project-atlas" machineName="Demo" cwd="/w" onOpenAutomation={() => {}}
      onOpenSession={onOpenSession} data={new Promise(() => {})} resolve={() => {}} />
  </ChatHarness>);
  await settle(scheduler);
}
const buttons = () => screen.getAllByRole('button').map(item => item.props.accessibilityLabel as string);

beforeEach(() => { jest.useFakeTimers(); });
afterEach(() => { disposeMachineData(); jest.runOnlyPendingTimers(); jest.useRealTimers(); });

test('the session sheet keeps context without inventing account usage', async () => {
  await show('agent-parent');
  expect(screen.getByText('Context')).toBeTruthy();
  expect(screen.queryByText('Account')).toBeNull();
});

// The agents bubble's sheet holds the agents. Defects: the session sheet still lists them, or a
// parent's sheet offers "Started by".
test("a parent's sheet offers Compact and lists no agents", async () => {
  await show('agent-parent');
  expect(screen.getByRole('button', { name: 'Compact' })).toBeTruthy();
  expect(screen.queryByText('Agents')).toBeNull();
  expect(screen.queryByText('Started by')).toBeNull();
  expect(buttons().some(label => label.startsWith('Token fixer'))).toBe(false);
});

// R5. Defects: "Started by" is not last, an agent offers Compact, or Started by opens the agent itself.
test("an agent's sheet ends with the session that started it, and has no Compact", async () => {
  const opened: string[] = [];
  await show('agent-token-fixer', id => opened.push(id));
  expect(screen.getByText('Context')).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Compact' })).toBeNull();
  expect(screen.queryByText('Agents')).toBeNull();
  expect(buttons().at(-1)).toBe('Started by, Harden token refresh');
  await fireEvent.press(screen.getByRole('button', { name: 'Started by, Harden token refresh' }));
  expect(opened).toEqual(['agent-parent']);
});
