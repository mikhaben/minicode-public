import { fireEvent, render } from '@testing-library/react-native';
import { PairingForm, RequestActions } from './index';
const tokens = { foreground: '#eee', background: '#111', accent: '#7af', error: '#f88' };
const shape = { radius: 7, disabledOpacity: 0.3, pressedOpacity: 0.6, answerKey: 'chat' };
test('pending or resolved approval cannot submit another decision', async () => {
  const approve = jest.fn(), request = { kind: 'approval' as const, requestId: 'real-request', title: 'Run tool' };
  const view = await render(<RequestActions {...shape} request={request} pending onApprove={approve} onAnswer={jest.fn()} />);
  await fireEvent.press(view.getByLabelText('Allow')); expect(approve).not.toHaveBeenCalled();
  await view.rerender(<RequestActions {...shape} request={{ ...request, decided: 'allow' }} pending={false} onApprove={approve} onAnswer={jest.fn()} />);
  expect(view.queryByRole('button')).toBeNull(); expect(view.getByText('Allowed')).toBeTruthy();
});
test('busy pairing disables submit and paste while field edits stay controlled', async () => {
  const change = jest.fn(), submit = jest.fn(), paste = jest.fn();
  const view = await render(<PairingForm value="https://host/pair#code=x" error="Expired" busy={false} onChange={change} onSubmit={submit} onPaste={paste} />);
  await fireEvent.changeText(view.getByLabelText('Pairing link'), 'new'); expect(change).toHaveBeenCalledWith('new');
  await view.rerender(<PairingForm value="new" busy onChange={change} onSubmit={submit} onPaste={paste} />);
  expect(view.queryByRole('alert')).toBeNull(); await fireEvent.press(view.getByLabelText('Continue')); await fireEvent.press(view.getByLabelText('Paste')); expect(submit).not.toHaveBeenCalled(); expect(paste).not.toHaveBeenCalled();
});


const question = { kind: 'question' as const, question: { requestId: 'q-real', title: 'Destination', questions: [{ id: 'dest', prompt: 'Choose destination', options: [{ id: 'a', label: 'Atlas' }, { id: 'b', label: 'Boreal' }], multiSelect: false, allowCustom: false }] } };
test('answers with the protocol option ID under its question ID', async () => {
  const answer = jest.fn(), view = await render(<RequestActions {...shape} request={question} pending={false} onApprove={jest.fn()} onAnswer={answer} />);
  await fireEvent.press(view.getByText('Boreal')); await fireEvent.press(view.getByText('Continue'));
  expect(answer).toHaveBeenCalledWith({ kind: 'answered', answers: { dest: ['b'] } });
});

test('question choices show selection and keep it visible but locked while a reply is pending', async () => {
  const answer = jest.fn();
  const palette = { ...tokens, surface: '#222', border: '#777' };
  const tree = (pending: boolean) => <RequestActions {...shape} request={question} pending={pending} tokens={palette} onApprove={jest.fn()} onAnswer={answer} />;
  const view = await render(tree(false));
  expect(view.getByRole('button', { name: 'Continue' })).toBeDisabled();
  const unselected = view.getByRole('button', { name: 'Boreal' });
  expect(unselected).toHaveStyle({ backgroundColor: palette.surface });
  await fireEvent.press(unselected);
  expect(view.getByRole('button', { name: 'Boreal', selected: true })).toHaveStyle({ backgroundColor: palette.foreground });
  expect(view.getByText('Boreal')).toHaveStyle({ color: palette.background });
  expect(view.getByRole('button', { name: 'Continue' })).toBeEnabled();
  await view.rerender(tree(true));
  expect(view.getByRole('button', { name: 'Boreal', selected: true })).toBeDisabled();
  expect(view.getByRole('button', { name: 'Boreal' })).toHaveStyle({ opacity: shape.disabledOpacity, borderRadius: shape.radius });
  await fireEvent.press(view.getByRole('button', { name: 'Atlas' }));
  await fireEvent.press(view.getByRole('button', { name: 'Continue' }));
  expect(view.getByRole('button', { name: 'Boreal', selected: true })).toBeTruthy();
  expect(answer).not.toHaveBeenCalled();
  await view.rerender(tree(false));
  await fireEvent.press(view.getByRole('button', { name: 'Continue' }));
  expect(answer).toHaveBeenCalledWith({ kind: 'answered', answers: { dest: ['b'] } });
});


test('a replacement request with equal question IDs cannot submit the prior choice', async () => {
  const answer = jest.fn(), view = await render(<RequestActions {...shape} request={question} pending={false} onApprove={jest.fn()} onAnswer={answer} />);
  await fireEvent.press(view.getByText('Atlas'));
  await view.rerender(<RequestActions {...shape} request={{ ...question, question: { ...question.question, requestId: 'next' } }} pending={false} onApprove={jest.fn()} onAnswer={answer} />);
  await fireEvent.press(view.getByText('Continue')); expect(answer).not.toHaveBeenCalled();
});
