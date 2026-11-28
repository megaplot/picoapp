import { nowMs } from './protocol';
import type { Variant } from './transports';

/** float32 samples: 64 KB, 1 MB, 4 MB, 16 MB, 64 MB. */
export const SIZES = [16 * 1024, 256 * 1024, 1024 * 1024, 4 * 1024 * 1024, 16 * 1024 * 1024];
const JSON_MAX_SAMPLES = 4 * 1024 * 1024;
const WARMUP = 3;

export function repsFor(n: number): number {
  if (n <= 1024 * 1024) return 30;
  if (n <= 4 * 1024 * 1024) return 15;
  return 8;
}

/**
 * Requests per measurement. WebKit clamps performance.now() to 1 ms, so small
 * payloads are timed as a back-to-back batch and divided (same in every engine).
 */
export function batchFor(n: number): number {
  if (n <= 16 * 1024) return 32;
  if (n <= 256 * 1024) return 8;
  if (n <= 1024 * 1024) return 4;
  return 1;
}

export function applicable(v: Variant, n: number): boolean {
  return !v.json || n <= JSON_MAX_SAMPLES;
}

export function fmtBytes(n: number): string {
  const b = n * 4;
  return b >= 1024 * 1024 ? `${b / 1024 / 1024} MB` : `${b / 1024} KB`;
}

/**
 * One measurement of `batch` back-to-back requests. All timestamps are epoch ms and
 * belong to the last request, except `batch_start` (first request sent) and
 * `callback_sum` (sum of all Python callback durations).
 */
export interface Sample {
  variant: string;
  n: number;
  seq: number;
  batch: number;
  batch_start: number;
  callback_sum: number;
  t_req: number;
  cb_start: number;
  cb_end: number;
  send: number;
  t_recv: number;
  t_ready: number;
}

let nextSeq = 1;

export async function measureOnce(v: Variant, n: number): Promise<Sample> {
  const batch = batchFor(n);
  const batchStart = nowMs();
  let callbackSum = 0;
  let s: Sample | null = null;
  for (let i = 0; i < batch; i++) {
    s = await requestOnce(v, n);
    callbackSum += s.cb_end - s.cb_start;
  }
  return { ...s!, batch, batch_start: batchStart, callback_sum: callbackSum };
}

async function requestOnce(v: Variant, n: number): Promise<Sample> {
  const seq = nextSeq++ % (1 << 24); // float32 represents the marker exactly
  const tReq = nowMs();
  const arrival = await v.fetch(n, seq);
  const { meta, samples } = arrival.decode();
  // "Use" the data minimally so nothing can stay lazy: first/last sample.
  const ok = samples.length === n && samples[0] === seq && Number.isFinite(samples[n - 1]);
  const tReady = nowMs();
  if (!ok || meta.seq !== seq) {
    throw new Error(
      `${v.id}: bad payload (len ${samples.length}/${n}, marker ${samples[0]}/${seq}, meta.seq ${meta.seq})`,
    );
  }
  return {
    variant: v.id,
    n,
    seq,
    batch: 1,
    batch_start: tReq,
    callback_sum: meta.cb_end_ms - meta.cb_start_ms,
    t_req: tReq,
    cb_start: meta.cb_start_ms,
    cb_end: meta.cb_end_ms,
    send: meta.send_ms,
    t_recv: arrival.tRecv,
    t_ready: tReady,
  };
}

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function runAll(
  variants: Variant[],
  onProgress: (msg: string, sample?: Sample) => void,
): Promise<Sample[]> {
  const out: Sample[] = [];
  for (const v of variants) {
    for (const n of SIZES) {
      if (!applicable(v, n)) continue;
      onProgress(`${v.id} ${fmtBytes(n)}`);
      for (let i = 0; i < WARMUP; i++) await measureOnce(v, n);
      for (let i = 0; i < repsFor(n); i++) {
        await pause(5);
        const s = await measureOnce(v, n);
        out.push(s);
        onProgress(`${v.id} ${fmtBytes(n)} ${i + 1}/${repsFor(n)}`, s);
      }
    }
    v.close?.();
  }
  return out;
}

export function median(xs: number[]): number {
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}
