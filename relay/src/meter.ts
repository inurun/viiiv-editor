import { FRAMES_PER_SECOND, MAX_FRAME_BURST } from "./limits.ts";

// A room sleeps only after a silence that would have filled this again, so nothing has to be stored.
export class Meter {
  #left = MAX_FRAME_BURST;
  #at = Date.now();

  take() {
    const now = Date.now();
    const gained = ((now - this.#at) / 1_000) * FRAMES_PER_SECOND;
    this.#left = Math.min(MAX_FRAME_BURST, this.#left + gained);
    this.#at = now;
    if (this.#left < 1) return false;
    this.#left--;
    return true;
  }
}
