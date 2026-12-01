import type { FetchLike } from '@minicode/host/pairing';

export const pairingFetch: FetchLike = (url, init) => globalThis.fetch(url, init);
