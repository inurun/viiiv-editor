import { createValue } from "@viiiv/client";
import { connectHost, type Pairing, type RemoteHost } from "@viiiv/remote";
import { getRandomBytes } from "expo-crypto";
import { AppState, Platform } from "react-native";

import { forgetPairing, loadLast, loadPairing, saveLast, savePairing } from "./pairing";
import { speaker } from "./player";
import { tracer } from "./trace";

export function deviceName() {
  if (Platform.OS === "android") return Platform.constants.Model;
  return Platform.OS === "ios" && Platform.isPad ? "iPad" : "iPhone";
}

const connect = (pairing: Pairing) =>
  connectHost({
    pairing,
    name: deviceName(),
    random: getRandomBytes,
    onPaired: savePairing,
    last: loadLast(),
    onOpened: saveLast,
    speaker,
    ...(tracer && {
      wrapSlots: tracer.slots,
      measure: (action, run) => tracer!.measure(`host.${action}`, run),
    }),
  });

const saved = loadPairing();

// Null while this device is not paired.
export const connection = createValue<RemoteHost | null>(saved && connect(saved));

export function pair(pairing: Pairing) {
  // Kept before the Host confirms it, because the Host may do so just before the app ends.
  savePairing(pairing);
  saveLast(null);
  connection.get()?.stop();
  connection.set(connect(pairing));
}

export function forget() {
  void forgetPairing();
  connection.get()?.stop();
  connection.set(null);
}

AppState.addEventListener("change", (state) => {
  if (state === "active") connection.get()?.wake();
});
