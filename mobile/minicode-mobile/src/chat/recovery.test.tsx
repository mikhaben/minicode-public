import { fireEvent, render, screen } from '@testing-library/react-native';
import { HostError } from '@minicode/host';
import { createManualScheduler, createMockHost } from '@minicode/host/mock';
import { disposeMachineData } from '../data/sourceData';
import { ContextSheet } from '../sheets/ContextSheet';
import { ChatHarness } from '../testing/chat';
import { counted, settle } from '../testing/home';
import { Composer, type ComposerSheets } from './Composer';
import { UsageLimitCard } from './UsageLimitCard';
import { serveDemo } from '../testing/machines';

const noSheets: ComposerSheets = { model: () => {}, effort: () => {}, access: async () => undefined, open: async () => undefined, objective: () => {} };
/** A queued message's sheet answering Remove. */
const removing: ComposerSheets = { ...noSheets, open: (async () => 'remove') as ComposerSheets['open'] };
const QUEUED = 'Then check keyboard navigation., actions';

function world(failMethod?: string, uncertain = false, applied = uncertain) {
  const scheduler = createManualScheduler();
  const source = createMockHost({ scenario: 'demo', scheduler });
  let fail = true;
  const recorded = counted(source, async (method, params, options) => {
    if (method === failMethod && fail) {
      fail = false;
      if (applied) await source.call(method, params, options);
      throw new HostError('Lost chat command', { uncertain });
    }
    return source.call(method, params, options);
  });
  serveDemo(recorded.host);
  return { scheduler, ...recorded };
}

async function composer(f: ReturnType<typeof world>, sheets = noSheets) {
  await render(<ChatHarness sessionId="session-rich"><Composer editing={false} onEditDone={() => {}} onAccepted={() => {}} sheets={sheets} /></ChatHarness>);
  await settle(f.scheduler);
}

beforeEach(() => jest.useFakeTimers());
afterEach(() => { disposeMachineData(); jest.runOnlyPendingTimers(); jest.useRealTimers(); });

test('a queue resume with a lost receipt stays retryable after the queue starts', async () => {
  const f = world('sessions.queue.resume', true);
  await composer(f);
  await fireEvent.press(screen.getByRole('button', { name: 'Resume the queue' }));
  await settle(f.scheduler);
  expect(screen.getByText(/Queue resume delivery not confirmed/)).toBeOnTheScreen();
  await fireEvent.press(screen.getByRole('button', { name: 'Retry original command' }));
  await settle(f.scheduler);
  expect(f.called('sessions.queue.resume')).toHaveLength(2);
  expect(screen.queryByText(/Queue resume delivery not confirmed/)).not.toBeOnTheScreen();
});
test('removing the last queued message with a lost receipt keeps its original retry visible', async () => {
  const f = world('sessions.queue.remove', true);
  await composer(f, removing);
  await fireEvent.press(screen.getByRole('button', { name: QUEUED }));
  await settle(f.scheduler);
  expect(screen.queryByRole('button', { name: QUEUED })).not.toBeOnTheScreen();
  expect(screen.getByText(/Queue removal delivery not confirmed/)).toBeOnTheScreen();
  await fireEvent.press(screen.getByRole('button', { name: 'Retry original command' }));
  await settle(f.scheduler);
  expect(f.called('sessions.queue.remove')).toHaveLength(2);
  expect(screen.queryByText(/Queue removal delivery not confirmed/)).not.toBeOnTheScreen();
});

// Review F4#3. Defect: a queue removal refused because the message already left the queue stays
// above the composer for the rest of the run.
test('a refused queue removal leaves once the queue no longer holds that message', async () => {
  const f = world('sessions.queue.remove', false, true);
  await composer(f, removing);
  await fireEvent.press(screen.getByRole('button', { name: QUEUED }));
  await settle(f.scheduler);
  expect(screen.queryByRole('button', { name: QUEUED })).not.toBeOnTheScreen();
  expect(screen.queryByText('Lost chat command')).not.toBeOnTheScreen();
});

test('a refused Dismiss stays visible on the usage limit notice', async () => {
  const f = world('sessions.usageLimit.update');
  await render(<ChatHarness sessionId="session-rich"><UsageLimitCard harness="claude" limit={{ resetsAt: 2000000000000 }} /></ChatHarness>);
  await settle(f.scheduler);
  await fireEvent.press(screen.getByRole('button', { name: 'Dismiss' }));
  await settle(f.scheduler);
  expect(screen.getByText('Lost chat command')).toBeOnTheScreen();
});

test('Compact delivery errors remain visible and can retry the original command', async () => {
  const f = world('sessions.compact', true);
  // The demo's session that reports its context, which Compact sits beside.
  await render(<ChatHarness sessionId="session-rich"><ContextSheet machineKey="mock-local" sessionId="session-rich" projectId="project-minicode" machineName="Demo" cwd="/Users/demo/code/minicode" onOpenAutomation={() => {}} onOpenSession={() => {}} data={new Promise(() => {})} resolve={() => {}} /></ChatHarness>);
  await settle(f.scheduler);
  await fireEvent.press(screen.getByRole('button', { name: 'Compact' }));
  await settle(f.scheduler);
  expect(screen.getByText(/Compact request delivery not confirmed/)).toBeOnTheScreen();
  await fireEvent.press(screen.getByRole('button', { name: 'Retry original command' }));
  await settle(f.scheduler);
  expect(f.called('sessions.compact')).toHaveLength(2);
  expect(screen.queryByText(/Compact request delivery not confirmed/)).not.toBeOnTheScreen();
});
