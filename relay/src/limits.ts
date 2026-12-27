export const MAX_FRAME_BYTES = 65_535;
export const MAX_CLIENTS = 16;
export const Close = {
  unsupported: 1003,
  tooLarge: 1009,
  refused: 4403,
  hostOffline: 4404,
  timeout: 4408,
  replaced: 4409,
  tooMany: 4429,
} as const;
