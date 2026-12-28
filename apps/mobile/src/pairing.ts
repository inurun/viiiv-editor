import type { ScriptKey } from "@viiiv/client";
import type { Pairing } from "@viiiv/remote";
import {
  deleteItemAsync,
  getItem,
  setItem,
  WHEN_UNLOCKED_THIS_DEVICE_ONLY,
} from "expo-secure-store";

const KEY = "pairing";
const LAST = "script";

function load<T>(key: string) {
  const saved = getItem(key);
  return saved === null ? null : (JSON.parse(saved) as T);
}

const save = (key: string, value: unknown) =>
  setItem(key, JSON.stringify(value), { keychainAccessible: WHEN_UNLOCKED_THIS_DEVICE_ONLY });

export const loadPairing = () => load<Pairing>(KEY);
export const savePairing = (pairing: Pairing) => save(KEY, pairing);

// The Script that this device had open.
export const loadLast = () => load<ScriptKey>(LAST);
export const saveLast = (at: ScriptKey | null) => save(LAST, at);

export const forgetPairing = () => Promise.all([deleteItemAsync(KEY), deleteItemAsync(LAST)]);
