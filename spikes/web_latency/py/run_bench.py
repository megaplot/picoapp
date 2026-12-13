"""Entry point: the Python process that, like `pa.run()`, launches the app.

    python py/run_bench.py --mode inproc            # A: Tauri inside this process
    python py/run_bench.py --mode sidecar-socket    # B: spawned Tauri, socket hop
    python py/run_bench.py --mode sidecar-shm       # B: spawned Tauri, shared memory hop
    python py/run_bench.py --mode browser [--browser chrome|firefox]

Every mode also starts the Python HTTP/WebSocket server (variant group 2). With
--autorun the UI runs all variants, posts the results, and the process exits;
results land in results/<label>.json.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from typing import Any

import numpy as np

from callback import memcpy_floor_ms, timed_callback
from pyserver import PyServer
from sidecar import SidecarHost

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "frontend" / "dist"
RESULTS = ROOT / "results"
SIDECAR_BIN = ROOT / "tauri_app" / "target" / "release" / "webspike-sidecar"
SIZES = [16 << 10, 256 << 10, 1 << 20, 4 << 20, 16 << 20]  # = frontend/src/lib/bench.ts


def serve(n: int, seq: int) -> tuple[np.ndarray, float, float]:
    return timed_callback(n, seq)


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("--mode", required=True,
                   choices=["inproc", "sidecar-socket", "sidecar-shm", "browser"])
    p.add_argument("--browser", choices=["chrome", "firefox", "none"], default="none",
                   help="browser mode: launch this browser headless (none: print URL)")
    p.add_argument("--autorun", action="store_true")
    p.add_argument("--label", help="results file name (default: derived from mode)")
    args = p.parse_args()

    label = args.label or (
        f"{args.mode}-{args.browser}" if args.mode == "browser" else args.mode
    )
    cleanups: list[Any] = []
    done = threading.Event()

    def on_results(results: dict[str, Any]) -> None:
        results["label"] = label
        results["memcpy_floor_ms"] = {str(n): memcpy_floor_ms(n) for n in SIZES}
        RESULTS.mkdir(exist_ok=True)
        out = RESULTS / f"{label}.json"
        out.write_text(json.dumps(results))
        print(f"wrote {out} ({len(results['samples'])} samples, error={results['error']})",
              flush=True)
        if args.autorun:
            done.set()

    config: dict[str, Any] = {
        "mode": args.mode, "python_url": "", "rust_url": "", "protocol_url": "",
        "autorun": args.autorun,
    }
    server = PyServer(config, DIST, on_results)
    python_url = server.start()
    config["python_url"] = python_url

    def exit_when_done() -> None:
        done.wait()
        for c in cleanups:
            try:
                c()
            except Exception as e:  # never keep the process alive over cleanup
                print(f"cleanup failed: {e!r}", flush=True)
        os._exit(0)  # the Tauri event loop holds the main thread in inproc mode

    threading.Thread(target=exit_when_done, daemon=True).start()

    if args.mode == "inproc":
        import _webspike

        _webspike.run(serve, args.mode, python_url, args.autorun)
    elif args.mode.startswith("sidecar"):
        hop = args.mode.removeprefix("sidecar-")
        tmp = tempfile.mkdtemp(prefix="webspike-")
        host = SidecarHost(os.path.join(tmp, "sock"), hop)
        host.start()
        child = subprocess.Popen([
            str(SIDECAR_BIN), args.mode, host.path, host.shm_name, python_url,
            "1" if args.autorun else "0",
        ])
        cleanups += [child.kill, host.close, lambda: shutil.rmtree(tmp, True)]
        child.wait()
        host.close()
    else:
        url = f"{python_url}/"
        if args.browser == "none":
            print(f"open {url}", flush=True)
            threading.Event().wait()
        # Snap browsers can't see the host's /tmp, but can see ~/snap/<name>/common.
        snap_dir = Path.home() / "snap" / args.browser / "common"
        profile = tempfile.mkdtemp(prefix="webspike-browser-",
                                   dir=snap_dir if snap_dir.is_dir() else None)
        if args.browser == "chrome":
            cmd = ["google-chrome", "--headless=new", f"--user-data-dir={profile}",
                   "--no-first-run", url]
        else:
            # Caution: the Ubuntu snap wrapper may hand the URL to an already running
            # Firefox despite --no-remote/--new-instance; close Firefox first.
            cmd = ["firefox", "--headless", "--no-remote", "--new-instance",
                   "--profile", profile, url]
        child = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        cleanups += [child.kill, lambda: shutil.rmtree(profile, True)]
        child.wait()
        done.wait()


if __name__ == "__main__":
    sys.exit(main())
