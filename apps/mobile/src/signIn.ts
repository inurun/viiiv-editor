import { everywhere } from "@viiiv/i18n";
import type { RemoteHost } from "@viiiv/remote";
import { openAuthSessionAsync, openBrowserAsync } from "expo-web-browser";
import { Linking, Platform } from "react-native";

import { connection } from "./connection";

const OFFICIAL_URL = "https://auth.viiiv.inurun.work";
// A release follows no other server, because the person types secrets there.
const AUTH_URL = __DEV__ ? (process.env.EXPO_PUBLIC_VIIIV_AUTH_URL ?? OFFICIAL_URL) : OFFICIAL_URL;
const AUTHORIZE = `${AUTH_URL}/api/auth/oauth2/authorize?`;
const RETURN = "work.inurun.viiiv:/oauth/callback";
// The code that comes back works for as long.
const RETURN_LIMIT_MS = 5 * 60_000;

export type SignInHost = Pick<RemoteHost, "state" | "accountManager">;

function untilOnline({ state }: SignInHost, limitMs: number) {
  if (state.get() === "online") return Promise.resolve();
  return new Promise<void>((resolve, reject) => {
    const stop = state.subscribe(() => {
      if (state.get() !== "online") return;
      end();
      resolve();
    });
    const limit = setTimeout(() => {
      end();
      reject(everywhere((t) => t.mobile.notConnected));
    }, limitMs);
    function end() {
      stop();
      clearTimeout(limit);
    }
  });
}

// The app was in the background, so the connection may be gone. The Host takes the same URL twice.
async function handOver(host: SignInHost, url: string) {
  const deadline = Date.now() + RETURN_LIMIT_MS;
  let isRepeated = false;
  for (;;) {
    // oxlint-disable-next-line no-await-in-loop
    await untilOnline(host, deadline - Date.now());
    try {
      // oxlint-disable-next-line no-await-in-loop
      await host.accountManager.finishSignIn(url);
      return;
    } catch (error) {
      // The first one may have done it, although its answer was lost.
      if (isRepeated && error === "already_signed_in") return;
      if (host.state.get() === "online") throw error;
      isRepeated = true;
    }
  }
}

// Signs the PC in with the browser of this device. The secret of the sign-in stays on the PC.
export async function signIn(host: SignInHost) {
  const page = await host.accountManager.startSignInOnDevice();
  if (!page.startsWith(AUTHORIZE)) {
    await host.accountManager.cancelSignIn();
    throw "sign_in_failed";
  }
  if (Platform.OS !== "ios") {
    // It comes back as a link, even after the person went to another app or the system ended this one.
    await openBrowserAsync(page);
    return;
  }
  const result = await openAuthSessionAsync(page, RETURN);
  if (result.type === "success") await handOver(host, result.url);
}

// The browser of the system already knows the person from the sign-in.
export const openAccountPage = async () => void (await Linking.openURL(`${AUTH_URL}/account`));

function follow(url?: string | null) {
  const host = connection.get();
  if (!host || !url?.startsWith(`${RETURN}?`)) return;
  // Any app can open such a link. The account tells what became of the right one.
  handOver(host, url).catch(() => {});
}

Linking.addEventListener("url", ({ url }) => follow(url));
void Linking.getInitialURL().then(follow);
