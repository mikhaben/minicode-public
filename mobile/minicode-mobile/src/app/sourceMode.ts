import { Directory, Paths } from 'expo-file-system';

export const SYNTHETIC_CASE: string | undefined = __DEV__ && process.env.EXPO_PUBLIC_MINICODE_SOURCE === 'host-mock'
  ? process.env.EXPO_PUBLIC_MINICODE_CASE || 'agents' : undefined;

export const SYNTHETIC_FOLDER = 'minicode-synthetic';
let syntheticRoots: { cache: Directory; document: Directory } | undefined;

function freshSyntheticRoots() {
  const parent = new Directory(Paths.cache, SYNTHETIC_FOLDER);
  if (parent.exists) parent.delete();
  const roots = { cache: new Directory(parent, 'cache'), document: new Directory(parent, 'documents') };
  roots.cache.create({ intermediates: true, idempotent: true });
  roots.document.create({ intermediates: true, idempotent: true });
  return roots;
}

export function storageRoot(kind: 'cache' | 'document'): Directory {
  if (SYNTHETIC_CASE === undefined) return kind === 'cache' ? Paths.cache : Paths.document;
  syntheticRoots ??= freshSyntheticRoots();
  return syntheticRoots[kind];
}
