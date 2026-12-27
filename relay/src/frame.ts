// Every frame between the Host and the Relay starts with a type and the number of a connection.
export const DATA = 0;
export const OPENED = 1;
export const CLOSED = 2;
const HEADER_BYTES = 5;

export function encode(type: number, connection: number, payload = new ArrayBuffer(0)) {
  const frame = new Uint8Array(HEADER_BYTES + payload.byteLength);
  const view = new DataView(frame.buffer);
  view.setUint8(0, type);
  view.setUint32(1, connection);
  frame.set(new Uint8Array(payload), HEADER_BYTES);
  return frame;
}

export function decode(frame: ArrayBuffer) {
  if (frame.byteLength < HEADER_BYTES) return null;
  const view = new DataView(frame);
  return {
    type: view.getUint8(0),
    connection: view.getUint32(1),
    payload: frame.slice(HEADER_BYTES),
  };
}
