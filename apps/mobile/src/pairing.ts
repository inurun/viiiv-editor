import type { Pairing } from "@viiiv/remote";
import {
  deleteItemAsync,
  getItem,
  setItem,
  WHEN_UNLOCKED_THIS_DEVICE_ONLY,
} from "expo-secure-store";

const KEY = "pairing";

export function loadPairing() {
  const saved = getItem(KEY);
  return saved === null ? null : (JSON.parse(saved) as Pairing);
}

export const savePairing = (pairing: Pairing) =>
  setItem(KEY, JSON.stringify(pairing), { keychainAccessible: WHEN_UNLOCKED_THIS_DEVICE_ONLY });

export const forgetPairing = () => deleteItemAsync(KEY);
