import * as SecureStore from 'expo-secure-store';
import * as Crypto from 'expo-crypto';
import { createCredentialRepository, type SecureStorage, type MachineToken } from '@minicode/platform-native';
import { SYNTHETIC_CASE } from '../app/sourceMode';

function memorySecureStorage(): SecureStorage {
  const values = new Map<string, string>();
  return {
    getItemAsync: async key => values.get(key) ?? null,
    setItemAsync: async (key, value) => { values.set(key, value); },
    deleteItemAsync: async key => { values.delete(key); },
  };
}
export const secureStorage: SecureStorage = SYNTHETIC_CASE === undefined ? SecureStore : memorySecureStorage();

export type { SecureStorage, MachineToken };
export function credentialRepository(storage: SecureStorage = secureStorage) {
  return createCredentialRepository({ namespace: 'minicode.public', storage, randomBytes: () => Crypto.getRandomBytes(16) });
}
export function readToken(environmentId: string, storage: SecureStorage = secureStorage): Promise<MachineToken | undefined> {
  return credentialRepository(storage).readToken(environmentId);
}
export function saveToken(environmentId: string, token: MachineToken, storage: SecureStorage = secureStorage): Promise<void> {
  return credentialRepository(storage).saveToken(environmentId, token);
}
export function deleteToken(environmentId: string, storage: SecureStorage = secureStorage): Promise<void> {
  return credentialRepository(storage).deleteToken(environmentId);
}
