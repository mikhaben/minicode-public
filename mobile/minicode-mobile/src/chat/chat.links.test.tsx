import 'expo';
import '../app/runtime';
import { Linking } from 'react-native';
import { fireEvent, screen, within } from '@testing-library/react-native';
import { disposeMachineData } from '../data/sourceData';
import { launchChat } from '../testing/chatWorld';
import { crafted } from './chat.fixture';

beforeEach(() => jest.useFakeTimers());
afterEach(() => {
  disposeMachineData();
  jest.runOnlyPendingTimers();
  jest.useRealTimers();
});

test('the chat feed opens sent and reply links with the X mark and a globe fallback', async () => {
  const sent = 'https://x.com/synthetic', reply = 'https://twitter.com/synthetic', fallback = 'https://example.invalid/path';
  const value = crafted();
  value.session.blocks = [
    { id: 'user-links', role: 'user', text: `See ${sent}.`, turn: { runId: 'r1', state: 'settled' } },
    { id: 'reply-links', role: 'assistant', text: `[Thread on X](${reply}) and [Unknown site](${fallback}).` },
  ];
  const open = jest.spyOn(Linking, 'openURL').mockResolvedValue(true);
  try {
    const world = await launchChat({ crafted: () => value });
    await world.openChat('crafted');
    expect(screen.getAllByTestId('website-mark-x', { includeHiddenElements: true })).toHaveLength(2);
    expect(screen.getByTestId('website-mark-globe', { includeHiddenElements: true })).toBeOnTheScreen();
    const sentLink = within(screen.getByTestId('turn:user:user-links')).getByRole('link');
    await fireEvent.press(sentLink);
    await fireEvent.press(screen.getByRole('link', { name: 'Thread on X' }));
    await fireEvent.press(screen.getByRole('link', { name: 'Unknown site' }));
    expect(open.mock.calls).toEqual([[sent], [reply], [fallback]]);
    expect(world.called('links.preview')).toEqual([{ method: 'links.preview', params: { url: sent } }]);
  } finally { open.mockRestore(); }
});
