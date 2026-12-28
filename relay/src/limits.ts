export const MAX_FRAME_BYTES = 65_535;
export const MAX_CLIENTS = 16;
// These hold for one user of a Relay that asks for accounts.
export const MAX_ROOMS = 4;
export const MAX_CONNECTIONS = 32;
// Each direction of each room has its own share, so MAX_ROOMS also bounds what one user can send.
export const FRAMES_PER_SECOND = 500;
export const MAX_FRAME_BURST = 5_000;
export const Close = {
  unsupported: 1003,
  tooLarge: 1009,
  refused: 4403,
  hostOffline: 4404,
  timeout: 4408,
  replaced: 4409,
  tooMany: 4429,
} as const;
