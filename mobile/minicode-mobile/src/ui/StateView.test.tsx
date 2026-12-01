import { AccessibilityInfo, StyleSheet } from 'react-native';
import { render, screen } from '@testing-library/react-native';
import type { TestInstance } from 'test-renderer';
import { StateView } from './StateView';

test('new retryable errors are announced once; loading and unrelated rerenders stay silent', async () => {
  const announce = jest.spyOn(AccessibilityInfo, 'announceForAccessibility').mockImplementation(() => {});
  try {
    await render(<StateView message="Loading conversation" loading />);
    expect(announce).not.toHaveBeenCalled();
    await screen.rerender(<StateView message="Conversation unavailable: disconnected" onRetry={() => {}} />);
    expect(screen.getByRole('alert')).toHaveTextContent('Conversation unavailable: disconnected');
    expect(screen.getByRole('button', { name: 'Retry' })).toBeEnabled();
    expect(announce).toHaveBeenCalledWith('Conversation unavailable: disconnected');
    await screen.rerender(<StateView message="Conversation unavailable: disconnected" onRetry={() => {}} />);
    expect(announce).toHaveBeenCalledTimes(1);
    await screen.rerender(<StateView message="Conversation unavailable: session_not_found" onRetry={() => {}} />);
    expect(announce).toHaveBeenLastCalledWith('Conversation unavailable: session_not_found');
    expect(announce).toHaveBeenCalledTimes(2);
  } finally { announce.mockRestore(); }
});

// D53, owner's MCP screenshot (2026-10-13). Defect: the spinner centred on a line of its own above
// left-aligned text, instead of on the text's line, before it.
test('a loading line holds its spinner before its text on one row', async () => {
  const spinners = (node: TestInstance) => node.queryAll(child => child.type === 'ActivityIndicator');
  await render(<StateView message="Loading MCP servers" loading />);
  let line: TestInstance | null = screen.getByText('Loading MCP servers');
  while (line && StyleSheet.flatten(line.props.style)?.flexDirection !== 'row') line = line.parent;
  expect(StyleSheet.flatten(line?.props.style)).toMatchObject({ flexDirection: 'row', alignItems: 'center' });
  expect(spinners(line!)).toHaveLength(1);
  expect(line!.children[0]).toBe(spinners(line!)[0]);
  await screen.rerender(<StateView message="No notes here" />);
  expect(spinners(screen.root!)).toHaveLength(0);
});
