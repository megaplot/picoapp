# Spike: Python → web UI data latency

Throwaway prototype, independent of the rest of the repo. Question: if picoapp
moved to a web-based UI (Tauri webview, or a plain browser), how long would it take
for a large NumPy array produced by a Python callback to become a usable
`Float32Array` in the UI? Is any web approach in the same league as the in-process
native UI?

## What is measured

The UI sends a request (a stand-in for a button click), Python runs the callback
(`py/callback.py`, returns `n` float32 samples, like audio), and the samples travel
to the UI. The clock stops when the UI holds a `Float32Array` it has checked: the
right length, the request's marker in sample 0, and the last sample readable.

- **overhead** = (click → usable array) − (Python callback duration). This is what
  the architecture costs, independent of how slow the user's code is.
- The floor is one `memcpy` of the samples in Python. A web renderer always runs in
  its own OS process (WebKitGTK's WebProcess, Chrome's renderer), so at least one
  copy across a process boundary is unavoidable. True zero-copy is impossible with
  any web engine (except the WebView2 shared buffers mentioned below).
- Payloads: 64 KB, 1 MB, 4 MB, 16 MB, 64 MB. JSON variants stop at 16 MB.
- WebKit clamps `performance.now()` to 1 ms. Small payloads are therefore timed as
  a back-to-back batch of requests (32/8/4 for 64 KB/1 MB/4 MB) and divided by the
  batch size, the same way in every engine. The per-stage breakdown in
  `results/summary.md` is per request and therefore only ~1 ms accurate under
  WebKit. Treat it as indicative only.

## The matrix

Binary variants share one wire format: a 64-byte header (seq, timestamps) followed
by the raw float32 bytes. JS decodes it as `new Float32Array(buf, 64, n)`, a view
with no copy and no parse. JSON variants send `{"meta": ..., "data": [...]}`. Python
uses orjson (the fastest realistic JSON), Rust uses serde_json.

**Group 1, Tauri's Rust side delivers the data.** It runs under both topologies:

| variant | how |
|---|---|
| `tauri-json` | `invoke()` command returning JSON (baseline) |
| `tauri-raw` | `invoke()` command returning `tauri::ipc::Response` (raw bytes → `ArrayBuffer`) |
| `tauri-channel` | `tauri::ipc::Channel<InvokeResponseBody::Raw>`. Payloads ≥ a threshold go eval → fetch internally |
| `tauri-protocol` | custom URI scheme (`spike://localhost/data`) read with `fetch()` |
| `rust-ws` | axum WebSocket server inside the Tauri process, binary frames |
| `rust-http` | axum HTTP server inside the Tauri process |

- **Topology A (`inproc`):** Tauri runs *inside* the Python process, built as a PyO3
  extension that runs on the main thread like picoapp's gpui UI today. Rust gets the
  array through the buffer protocol.
- **Topology B (`sidecar-*`):** `run()` spawns the Tauri binary, which fetches from
  Python over a Unix socket. The bytes travel either on the socket (`sidecar-socket`)
  or through a `multiprocessing.shared_memory` block mapped in Rust (`sidecar-shm`).

**Group 2, Python serves the webview directly** (aiohttp in a background thread):
`py-ws`, `py-ws-json`, `py-http`, `py-http-json`. Topology doesn't change their data
path, since Tauri is then only the window. They run in every Tauri mode and in
plain headless Chrome (`browser-chrome`).

## Results (Linux x86_64, Tauri 2.13 / WebKitGTK 2.52, headless Chrome 155, Xvfb)

Full tables (with p90 and stage breakdowns): [`results/summary.md`](results/summary.md).
Raw samples: `results/*.json`.

![overhead vs payload](results/overhead.png)

Median overhead in ms, topology A (`inproc`, WebKitGTK) vs. plain Chrome:

| variant | 64 KB | 1 MB | 4 MB | 16 MB | 64 MB |
|---|---|---|---|---|---|
| *memcpy floor* | 0.00 | 0.01 | 0.05 | 0.19 | 1.56 |
| tauri-json | 0.84 | 12.5 | 53.0 | 309 | – |
| tauri-raw | 0.15 | 0.98 | 3.44 | 21.5 | 290 |
| tauri-channel | 0.28 | 1.10 | 3.44 | 22.3 | 286 |
| tauri-protocol | 0.12 | 0.98 | 3.20 | 22.3 | 292 |
| rust-ws | 0.09 | 0.73 | 2.44 | 16.9 | 74 |
| rust-http | 0.19 | 1.11 | 5.43 | 48.9 | 338 |
| py-ws | 0.12 | 0.86 | 2.44 | 16.9 | 81 |
| py-http | 0.20 | 1.11 | 5.39 | 48.0 | 330 |
| py-ws-json | 0.78 | 12.5 | 50.7 | 219 | – |
| **Chrome: py-ws** | **0.06** | **0.36** | **1.27** | **5.0** | **40** |
| Chrome: py-http | 0.32 | 0.96 | 2.84 | 9.4 | 36 |
| Chrome: py-ws-json | 0.68 | 11.0 | 42.5 | 193 | – |

### Findings

1. **JSON is out.** It costs ~12 ms per MB of float32 (serialize + parse), 15–20×
   the binary variants, in every engine. Binary transfer is a must, and every
   binary variant tested decodes for free (a typed-array view).
2. **Process topology barely matters.** A, B-socket and B-shm agree to within
   ~0.2 ms at 4 MB and within noise elsewhere. The Python→Rust hop is a local memcpy
   (≈0.05 ms per 4 MB); the expensive hop is native → web renderer, which every
   topology pays. Shared memory gives no measurable win over the socket at these
   sizes.
3. **A Rust server in the middle buys nothing.** `py-ws` ≈ `rust-ws`, and
   `py-http` ≈ `rust-http`. Python's asyncio sends a 64 MB `memoryview` as fast as
   axum.
4. **WebSocket binary frames are the best transport** in both engines. Among
   Tauri's own IPC paths, raw `Response`, `Channel` and the custom protocol are
   equivalent and a little slower than WebSocket up to 16 MB.
5. **WebKitGTK is the bottleneck, and it degrades sharply with size.** Its
   HTTP/custom-protocol/IPC paths (all go through WebKit's resource loading) take
   ~290–340 ms for 64 MB vs. ~75 ms for WebSocket. WebSocket in WebKitGTK is still
   ~2–3× slower than in Chrome (16.9 vs 5.0 ms at 16 MB). Tauri on Linux means
   WebKitGTK; on macOS it's WKWebView, on Windows WebView2 (Chromium), neither
   measured here.
6. **Absolute numbers for the "few seconds of audio" case are fine.** 4 MB
   (~20 s of mono 48 kHz float32) reaches the UI in ~2.4 ms (WebKitGTK) or ~1.3 ms
   (Chrome) beyond the callback itself, i.e. well within one 60 Hz frame. Small
   payloads round-trip in 0.06–0.12 ms. Interactive slider → callback → redraw
   latency is not limited by a WebSocket transport. Only tens of MB per update push
   it into visible territory (Chrome ~5 ms per 16 MB, WebKitGTK ~17 ms).
7. The in-process native UI keeps a structural advantage only for very large data:
   it can render straight from the NumPy buffer, with 0 copies, which the current
   gpui version doesn't do yet either (`extract::<Vec<f64>>()`). A web UI pays at
   least 1 copy plus the engine's IPC.

What this suggests for picoapp (an interpretation, not a decision): latency does not
rule out a web UI, provided transfer is binary over a WebSocket. Since a Python
WebSocket server is as fast as a Rust one, the data path needs no native code, and
the remaining question is only who provides the window (Tauri/WebKitGTK, a system
browser in app mode, pywebview, …). That is mostly a packaging and UX trade-off.

### Caveats

- Measured on Xvfb (software rendering), one machine, Linux only. Rendering isn't
  involved in the measured path, but `./run_all.sh` with your own `DISPLAY` would
  confirm. macOS (WKWebView) and Windows (WebView2) are untested.
- The "use" of the data is minimal (check first/last sample). Plotting 16M points
  costs far more than the transfer in any engine; that cost is the same for every
  variant and not measured here.
- Firefox is not in the results: the Ubuntu snap handed the headless launch to a
  running Firefox. A run like that is in `results/unreliable/` (py-ws ≈ 32 ms per
  16 MB, py-http ≈ 16 ms per 16 MB). Use `WITH_FIREFOX=1 ./run_all.sh` with Firefox
  closed to measure it properly.

## Research notes: options not implemented

- **WebView2 shared buffers** (`CreateSharedBuffer` / `PostSharedBufferToScript`):
  real shared memory between the native host and a webview's JS as an
  `ArrayBuffer`. This is the only true zero-copy native → web path known to me.
  It's Windows-only (Tauri on Windows uses WebView2 but doesn't expose it).
  WebKitGTK and WKWebView have no equivalent.
- **SharedArrayBuffer**: shared between JS threads/workers only, and it needs
  cross-origin isolation (COOP/COEP headers). It can't map native or Python memory,
  so it doesn't help the Python → UI hop.
- **Memory-mapped files / File System Access API**: browsers expose no mmap. File
  APIs read through copies and are Chromium-only, and slower than a socket anyway.
- **WebTransport** (HTTP/3 over QUIC): needs TLS certificates even locally, and
  browser support is uneven (no support in WebKitGTK as far as I know). It brings
  nothing over a local WebSocket for one stream.
- **WebRTC DataChannel**: SCTP with message chunking and a signaling setup. It's
  designed for peer-to-peer over networks; locally slower and more complex than a
  WebSocket.
- **Server-Sent Events**: text only, so it would need base64 (+33 % size and a
  decode step). Strictly worse than WebSocket for binary.
- **Streaming** (`fetch` + `ReadableStream`, or chunked WebSocket messages): doesn't
  lower total latency but would let the UI start processing (e.g. audio playback)
  before the last byte arrives. Worth revisiting for very large arrays.
- **Engine choice**: embedding Chromium (CEF, Electron) would give Chrome's numbers
  everywhere at the cost of a ~100 MB+ distribution. Opening the user's
  Chrome/Edge in `--app` mode gives them with no native code at all (the
  NiceGUI/Eel approach).

## Running it

Needs node/npm, cargo, uv and WebKitGTK dev packages (Tauri's Linux prerequisites).

```sh
./build.sh                       # venv, frontend, sidecar binary, in-process extension
DISPLAY=:99 ./run_all.sh         # all modes headless (start Xvfb: ../../scripts/qa/xvfb_start)
venv/bin/python py/analyze.py    # re-summarize results/*.json

# interactive: a window/page with per-variant "once" buttons and "Run all selected"
cd py && ../venv/bin/python run_bench.py --mode inproc
cd py && ../venv/bin/python run_bench.py --mode browser   # prints a URL to open
```

Layout: `frontend/` (Svelte 5 + TS: `src/lib/transports.ts` has one client per
variant, `bench.ts` the runner), `tauri_app/` (one crate: `src/lib.rs` has the Tauri
commands, protocol and axum servers; `python.rs` the in-process extension `_webspike`;
`main.rs`/`sidecar.rs` the spawned binary), `py/` (`run_bench.py` is the `run()`
stand-in; `pyserver.py`, `sidecar.py`, `callback.py`, `analyze.py`).
