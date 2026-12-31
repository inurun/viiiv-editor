// The parts of the Expo modules that run without a device.
const store = new Map<string, string>();

export const WHEN_UNLOCKED_THIS_DEVICE_ONLY = 0;
export const getItem = (key: string) => store.get(key) ?? null;
export const setItem = (key: string, value: string) => void store.set(key, value);
export const deleteItemAsync = async (key: string) => void store.delete(key);

export const device = { languages: ["ja-JP"] };
export const getLocales = () => device.languages.map((languageTag) => ({ languageTag }));

export const randomUUID = () => crypto.randomUUID();
export const clipboard = { text: "" };
export const setStringAsync = async (text: string) => {
  clipboard.text = text;
  return true;
};

export const getRandomBytes = (length: number) => crypto.getRandomValues(new Uint8Array(length));

export const useCameraPermissions = () => [null, async () => ({ granted: false })];
export const CameraView = () => null;

export const players: {
  uri: string;
  isRemoved: boolean;
  // What was done to it, in order.
  calls: string[];
  report: (status: object) => void;
}[] = [];
const noop = () => {};
export const setAudioModeAsync = async () => {};
export function createAudioPlayer({ uri }: { uri: string }) {
  const player: (typeof players)[number] = { uri, isRemoved: false, calls: [], report: noop };
  players.push(player);
  return {
    addListener(_: string, listener: (status: object) => void) {
      player.report = listener;
    },
    currentTime: 0,
    play: () => void player.calls.push("play"),
    seekTo: async (seconds: number) => void player.calls.push(`seek ${seconds}`),
    remove() {
      player.isRemoved = true;
    },
  };
}

export const files = new Map<string, Uint8Array>();
export const Paths = { cache: "cache" };
export class File {
  readonly uri: string;
  constructor(...parts: string[]) {
    this.uri = parts.join("/");
  }
  create() {
    files.set(this.uri, new Uint8Array());
  }
  write(bytes: Uint8Array) {
    files.set(this.uri, bytes);
  }
  delete() {
    files.delete(this.uri);
  }
}

type AuthResult = { type: "success"; url: string } | { type: "cancel" };
// What the person does in the browser of this device.
export const browser = {
  opened: [] as string[],
  answer: { type: "cancel" } as AuthResult,
};
export const openBrowserAsync = async (url: string) => void browser.opened.push(url);
export async function openAuthSessionAsync(url: string) {
  browser.opened.push(url);
  return browser.answer;
}
