#!/bin/bash
# Builds everything the spike needs into ./venv (created on first run).
set -euo pipefail
cd "$(dirname "$0")"
[[ -d venv ]] || { uv venv venv && VIRTUAL_ENV=$PWD/venv uv pip install numpy aiohttp orjson maturin matplotlib; }
(cd frontend && npm ci --silent && npm run build)
# The frontend is embedded into the Tauri binaries at compile time.
touch tauri_app/src/lib.rs
(cd tauri_app && cargo build --release --bin webspike-sidecar)
(cd tauri_app && VIRTUAL_ENV=$PWD/../venv ../venv/bin/maturin develop --release)
