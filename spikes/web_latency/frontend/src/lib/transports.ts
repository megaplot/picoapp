import { Channel, invoke } from '@tauri-apps/api/core';
import {
  decodeBinary,
  decodeJson,
  nowMs,
  type JsonPayload,
  type Received,
} from './protocol';

export interface Config {
  /** e.g. "inproc", "sidecar-socket", "sidecar-shm", "browser" */
  mode: string;
  python_url: string;
  /** Empty when there is no Tauri/Rust side (browser mode). */
  rust_url: string;
  /** Base URL of Tauri's custom `spike` URI scheme. */
  protocol_url: string;
  autorun: boolean;
}

export const isTauri = '__TAURI_INTERNALS__' in window;

/** What a transport hands back: when the raw data arrived, and how to decode it. */
export interface Arrival {
  tRecv: number;
  decode: () => Received;
}

export interface Variant {
  id: string;
  label: string;
  group: 'tauri' | 'python';
  json: boolean;
  needsTauri: boolean;
  fetch: (n: number, seq: number) => Promise<Arrival>;
  close?: () => void;
}

function binaryArrival(buf: ArrayBuffer): Arrival {
  const tRecv = nowMs();
  return { tRecv, decode: () => decodeBinary(buf) };
}

function jsonArrival(payload: JsonPayload): Arrival {
  const tRecv = nowMs();
  return { tRecv, decode: () => decodeJson(payload) };
}

async function httpBinary(url: string): Promise<Arrival> {
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`${url}: HTTP ${resp.status}`);
  return binaryArrival(await resp.arrayBuffer());
}

async function httpJson(url: string): Promise<Arrival> {
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`${url}: HTTP ${resp.status}`);
  return jsonArrival(await resp.json());
}

/** One persistent socket, one request in flight at a time (the bench is sequential). */
class WsClient {
  private ws: WebSocket | null = null;
  private pending: { resolve: (a: Arrival) => void; reject: (e: Error) => void } | null =
    null;

  constructor(private url: string, private json: boolean) {}

  private async connect(): Promise<WebSocket> {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) return this.ws;
    const ws = new WebSocket(this.url);
    ws.binaryType = 'arraybuffer';
    await new Promise<void>((resolve, reject) => {
      ws.onopen = () => resolve();
      ws.onerror = () => reject(new Error(`cannot connect to ${this.url}`));
    });
    ws.onmessage = (ev: MessageEvent) => {
      const p = this.pending;
      this.pending = null;
      if (!p) return;
      try {
        if (typeof ev.data === 'string') {
          // JSON.parse is part of the receive cost, like Tauri's own invoke JSON path.
          p.resolve(jsonArrival(JSON.parse(ev.data)));
        } else {
          p.resolve(binaryArrival(ev.data as ArrayBuffer));
        }
      } catch (e) {
        p.reject(e as Error);
      }
    };
    ws.onclose = () => {
      this.pending?.reject(new Error(`${this.url} closed`));
      this.pending = null;
      this.ws = null;
    };
    this.ws = ws;
    return ws;
  }

  async fetch(n: number, seq: number): Promise<Arrival> {
    const ws = await this.connect();
    return new Promise<Arrival>((resolve, reject) => {
      this.pending = { resolve, reject };
      ws.send(JSON.stringify({ n, seq, json: this.json }));
    });
  }

  close() {
    this.ws?.close();
    this.ws = null;
  }
}

export function makeVariants(cfg: Config): Variant[] {
  const toWs = (url: string) => url.replace(/^http/, 'ws') + '/ws';
  const variants: Variant[] = [];

  if (cfg.rust_url) {
    const rustWs = new WsClient(toWs(cfg.rust_url), false);
    variants.push(
      {
        id: 'tauri-json',
        label: 'Tauri command → JSON',
        group: 'tauri',
        json: true,
        needsTauri: true,
        fetch: async (n, seq) =>
          jsonArrival(await invoke<JsonPayload>('fetch_json', { n, seq })),
      },
      {
        id: 'tauri-raw',
        label: 'Tauri command → ipc::Response (raw)',
        group: 'tauri',
        json: false,
        needsTauri: true,
        fetch: async (n, seq) =>
          binaryArrival(await invoke<ArrayBuffer>('fetch_raw', { n, seq })),
      },
      {
        id: 'tauri-channel',
        label: 'Tauri ipc::Channel (raw)',
        group: 'tauri',
        json: false,
        needsTauri: true,
        fetch: (n, seq) =>
          new Promise<Arrival>((resolve, reject) => {
            const ch = new Channel<ArrayBuffer>();
            ch.onmessage = (buf) => resolve(binaryArrival(buf));
            invoke('fetch_channel', { n, seq, onData: ch }).catch(reject);
          }),
      },
      {
        id: 'tauri-protocol',
        label: 'Tauri custom URI scheme + fetch()',
        group: 'tauri',
        json: false,
        needsTauri: true,
        fetch: (n, seq) => httpBinary(`${cfg.protocol_url}/data?n=${n}&seq=${seq}`),
      },
      {
        id: 'rust-ws',
        label: 'Rust WebSocket (binary)',
        group: 'tauri',
        json: false,
        needsTauri: false,
        fetch: (n, seq) => rustWs.fetch(n, seq),
        close: () => rustWs.close(),
      },
      {
        id: 'rust-http',
        label: 'Rust HTTP (binary)',
        group: 'tauri',
        json: false,
        needsTauri: false,
        fetch: (n, seq) => httpBinary(`${cfg.rust_url}/data?n=${n}&seq=${seq}`),
      },
    );
  }

  const pyWs = new WsClient(toWs(cfg.python_url), false);
  const pyWsJson = new WsClient(toWs(cfg.python_url), true);
  variants.push(
    {
      id: 'py-ws',
      label: 'Python WebSocket (binary)',
      group: 'python',
      json: false,
      needsTauri: false,
      fetch: (n, seq) => pyWs.fetch(n, seq),
      close: () => pyWs.close(),
    },
    {
      id: 'py-ws-json',
      label: 'Python WebSocket (JSON)',
      group: 'python',
      json: true,
      needsTauri: false,
      fetch: (n, seq) => pyWsJson.fetch(n, seq),
      close: () => pyWsJson.close(),
    },
    {
      id: 'py-http',
      label: 'Python HTTP (binary)',
      group: 'python',
      json: false,
      needsTauri: false,
      fetch: (n, seq) => httpBinary(`${cfg.python_url}/data?n=${n}&seq=${seq}`),
    },
    {
      id: 'py-http-json',
      label: 'Python HTTP (JSON)',
      group: 'python',
      json: true,
      needsTauri: false,
      fetch: (n, seq) => httpJson(`${cfg.python_url}/json?n=${n}&seq=${seq}`),
    },
  );

  return variants.filter((v) => !v.needsTauri || isTauri);
}

export async function loadConfig(): Promise<Config> {
  if (isTauri) return invoke<Config>('get_config');
  const resp = await fetch('/config');
  return resp.json();
}
