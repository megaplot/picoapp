"""Python-side HTTP + WebSocket server (variant group 2), plus /config and /results.

Runs its own asyncio loop in a background thread, so it works next to an
in-process Tauri event loop (which holds the main thread).
"""

import asyncio
import json
import threading
from collections.abc import Callable
from pathlib import Path
from typing import Any

import orjson
from aiohttp import WSMsgType, web

from callback import HEADER_BYTES, frame, now_ms, pack_header, timed_callback

CORS = {"Access-Control-Allow-Origin": "*"}


def _json_payload(n: int, seq: int) -> bytes:
    samples, t0, t1 = timed_callback(n, seq)
    meta = {"seq": seq, "cb_start_ms": t0, "cb_end_ms": t1, "send_ms": 0.0}
    payload = {"meta": meta, "data": samples}
    # orjson serializes numpy directly: the fastest realistic JSON baseline. send_ms is
    # stamped after serialization, so serialization counts as "callback→send".
    body = orjson.dumps(payload, option=orjson.OPT_SERIALIZE_NUMPY)
    send = json.dumps(now_ms()).encode()
    return body.replace(b'"send_ms":0.0', b'"send_ms":' + send, 1)


class PyServer:
    def __init__(
        self,
        config: dict[str, Any],
        static_dir: Path,
        on_results: Callable[[dict[str, Any]], None],
    ) -> None:
        self.config = config
        self.static_dir = static_dir
        self.on_results = on_results
        self.port = 0
        self._ready = threading.Event()

    def _app(self) -> web.Application:
        app = web.Application(client_max_size=512 * 1024 * 1024)
        app.router.add_get("/config", self._config)
        app.router.add_get("/data", self._data)
        app.router.add_get("/json", self._json)
        app.router.add_get("/ws", self._ws)
        app.router.add_post("/results", self._results)
        app.router.add_options("/results", self._preflight)
        app.router.add_get("/", self._index)
        app.router.add_static("/assets", self.static_dir / "assets")
        return app

    async def _index(self, _: web.Request) -> web.FileResponse:
        return web.FileResponse(self.static_dir / "index.html")

    async def _config(self, _: web.Request) -> web.Response:
        return web.json_response(self.config, headers=CORS)

    async def _data(self, req: web.Request) -> web.StreamResponse:
        n, seq = int(req.query["n"]), int(req.query["seq"])
        samples, t0, t1 = timed_callback(n, seq)
        resp = web.StreamResponse(headers=CORS)
        resp.content_type = "application/octet-stream"
        resp.content_length = HEADER_BYTES + samples.nbytes
        await resp.prepare(req)
        # No framing copy: header and the array's own memory are written separately.
        await resp.write(pack_header(seq, n, t0, t1, now_ms()))
        await resp.write(memoryview(samples).cast("B"))
        await resp.write_eof()
        return resp

    async def _json(self, req: web.Request) -> web.Response:
        body = _json_payload(int(req.query["n"]), int(req.query["seq"]))
        return web.Response(body=body, content_type="application/json", headers=CORS)

    async def _ws(self, req: web.Request) -> web.WebSocketResponse:
        ws = web.WebSocketResponse(max_msg_size=0, compress=False)
        await ws.prepare(req)
        async for msg in ws:
            if msg.type != WSMsgType.TEXT:
                break
            r = json.loads(msg.data)
            n, seq = int(r["n"]), int(r["seq"])
            if r.get("json"):
                await ws.send_str(_json_payload(n, seq).decode())
            else:
                samples, t0, t1 = timed_callback(n, seq)
                await ws.send_bytes(frame(seq, samples, t0, t1))
        return ws

    async def _preflight(self, _: web.Request) -> web.Response:
        return web.Response(headers={**CORS, "Access-Control-Allow-Headers": "*"})

    async def _results(self, req: web.Request) -> web.Response:
        self.on_results(await req.json())
        return web.Response(text="ok", headers=CORS)

    async def _serve(self) -> None:
        runner = web.AppRunner(self._app(), access_log=None)
        await runner.setup()
        site = web.TCPSite(runner, "127.0.0.1", 0)
        await site.start()
        server = site._server
        assert isinstance(server, asyncio.base_events.Server)
        self.port = server.sockets[0].getsockname()[1]
        self._ready.set()
        await asyncio.Event().wait()

    def start(self) -> str:
        threading.Thread(target=asyncio.run, args=(self._serve(),), daemon=True).start()
        self._ready.wait()
        return f"http://127.0.0.1:{self.port}"
