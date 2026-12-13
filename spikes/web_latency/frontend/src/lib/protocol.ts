// Wire format shared by every binary variant (see ../../../README.md):
// a 64-byte little-endian header followed by the raw float32 samples.
//
//   0  u32 magic (0x50494b4f)
//   4  u32 seq
//   8  f64 n (number of samples)
//  16  f64 cb_start_ms  (epoch ms, Python, right before the callback)
//  24  f64 cb_end_ms    (epoch ms, Python, right after the callback)
//  32  f64 send_ms      (epoch ms, delivering server, right before sending)
//  40  padding up to 64
export const HEADER_BYTES = 64;
export const MAGIC = 0x50494b4f;

export interface Meta {
  seq: number;
  cb_start_ms: number;
  cb_end_ms: number;
  send_ms: number;
}

export interface Received {
  meta: Meta;
  samples: Float32Array;
}

/** Epoch milliseconds with sub-ms resolution (as far as the engine allows). */
export function nowMs(): number {
  return performance.timeOrigin + performance.now();
}

/** Zero-copy: the samples are a view into the received buffer. */
export function decodeBinary(buf: ArrayBuffer): Received {
  const view = new DataView(buf, 0, HEADER_BYTES);
  const magic = view.getUint32(0, true);
  if (magic !== MAGIC) {
    throw new Error(`bad magic ${magic.toString(16)} (len ${buf.byteLength})`);
  }
  const n = view.getFloat64(8, true);
  const meta: Meta = {
    seq: view.getUint32(4, true),
    cb_start_ms: view.getFloat64(16, true),
    cb_end_ms: view.getFloat64(24, true),
    send_ms: view.getFloat64(32, true),
  };
  return { meta, samples: new Float32Array(buf, HEADER_BYTES, n) };
}

export interface JsonPayload {
  meta: Meta;
  data: number[];
}

export function decodeJson(payload: JsonPayload): Received {
  return { meta: payload.meta, samples: Float32Array.from(payload.data) };
}
