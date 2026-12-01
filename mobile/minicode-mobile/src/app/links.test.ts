import { parseWidgetLink } from './links';

// Widgets plan task 2.5. Defects: a widget tap that lands on the wrong screen, or a malformed or
// foreign URL that navigates somewhere instead of nowhere.
test.each([
  ['minicode-public://session/0f1e2d3c-aaaa-bbbb-cccc-111122223333/s-9', { route: 'Chat', machine: '0f1e2d3c-aaaa-bbbb-cccc-111122223333', sessionId: 's-9' }],
  ['minicode-public://accounts/env-1', null],
  ['minicode-public://pair', { route: 'Pair' }],
  ['minicode://pair', null],
  ['minicode://session/env-1/s-9', null],
  ['minicode-public://session/env-1', null],
  ['minicode-public://session/env-1/s-9/extra', null],
  ['minicode-public://accounts/../etc', null],
  ['https://example.com/session/env-1/s-9', null],
  ['minicode-public://settings', null],
])('%s', (url, expected) => {
  expect(parseWidgetLink(url)).toEqual(expected);
});
