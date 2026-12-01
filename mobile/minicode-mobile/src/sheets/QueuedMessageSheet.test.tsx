import { fireEvent, render, screen } from '@testing-library/react-native';
import { DEFAULT_APPEARANCE, deriveTheme } from '@minicode/theme';
import { QueuedMessageSheet } from './QueuedMessageSheet';

test('offers neutral Steer and preserves the queued message actions', async () => {
  const resolve = jest.fn();
  await render(<QueuedMessageSheet text="Check navigation" clearable data={undefined} resolve={resolve} />);
  expect(screen.getByText('Steer')).toHaveStyle({ color: deriveTheme(DEFAULT_APPEARANCE).text });
  expect(screen.queryByText('Force steer')).not.toBeOnTheScreen();
  for (const [label, action] of [['Steer', 'steer'], ['Edit', 'edit'], ['Remove', 'remove'], ['Clear queue', 'clear']]) {
    await fireEvent.press(screen.getByRole('button', { name: label }));
    expect(resolve).toHaveBeenLastCalledWith(action);
  }
});

