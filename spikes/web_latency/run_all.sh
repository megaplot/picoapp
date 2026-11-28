#!/bin/bash
# Runs every mode with --autorun, then summarizes into results/summary.md.
# DISPLAY=:99 (Xvfb, see ../../scripts/qa/README.md) keeps windows off your screen;
# set DISPLAY to your own display to measure there instead.
set -euo pipefail
cd "$(dirname "$0")/py"
PY=../venv/bin/python
for mode in inproc sidecar-socket sidecar-shm; do
    timeout 900 $PY run_bench.py --mode $mode --autorun
done
# Firefox is opt-in (WITH_FIREFOX=1): the Ubuntu snap may open the page in your
# running Firefox instead of a headless one.
browsers=(chrome)
[[ "${WITH_FIREFOX:-0}" == 1 ]] && browsers+=(firefox)
for browser in "${browsers[@]}"; do
    timeout 900 $PY run_bench.py --mode browser --browser $browser --autorun
done
$PY analyze.py >/dev/null
echo "see results/summary.md and results/overhead.png"
