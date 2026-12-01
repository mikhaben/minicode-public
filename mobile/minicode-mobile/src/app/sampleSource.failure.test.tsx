import { render, screen } from '@testing-library/react-native';
import * as SecureStore from 'expo-secure-store';
import { fakeFileSystem } from '../testing/fakeFileSystem';
import { clearSampleEnvironment, LIVE_FILES, liveFiles, outsideSample, plant, sampleEnvironment } from '../testing/sampleSource';

jest.mock('./sampleSourceLoader', () => ({ loadSampleSource: async () => jest.requireActual('./source.synthetic') }));
afterEach(clearSampleEnvironment);

// Defect: an unknown case falls back to the installed app's machines and Keychain.
test('an unknown sample case shows its failure and never falls back to live data', async () => {
  plant(fakeFileSystem, LIVE_FILES);
  sampleEnvironment('no-such-case');
  const App = jest.requireActual<typeof import('../../App')>('../../App').default;
  const view = await render(<App />);
  expect(await screen.findByText(/^Sample data did not start: unknown scenario "no-such-case"/)).toBeOnTheScreen();
  view.unmount();
  expect(liveFiles(fakeFileSystem)).toEqual(LIVE_FILES);
  expect(outsideSample(fakeFileSystem)).toEqual([]);
  expect([SecureStore.getItemAsync, SecureStore.setItemAsync, SecureStore.deleteItemAsync].map(fn => jest.mocked(fn).mock.calls.length)).toEqual([0, 0, 0]);
});
