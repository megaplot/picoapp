"""Summarizes results/*.json into results/summary.md (+ results/overhead.png).

The headline number is the *overhead*: click → usable Float32Array in JS, minus
the Python callback itself (which no transport can avoid).
"""

import json
from collections import defaultdict
from pathlib import Path
from typing import Any

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
RESULTS = ROOT / "results"
ORDER = ["inproc", "sidecar-socket", "sidecar-shm", "browser-chrome", "browser-firefox"]


def fmt_size(n: int) -> str:
    b = n * 4
    return f"{b // (1 << 20)} MB" if b >= 1 << 20 else f"{b // 1024} KB"


def load() -> list[dict[str, Any]]:
    runs = [json.loads(p.read_text()) for p in sorted(RESULTS.glob("*.json"))]
    rank = {k: i for i, k in enumerate(ORDER)}
    return sorted(runs, key=lambda r: rank.get(r["label"], 99))


def stats(samples: list[dict[str, float]]) -> dict[str, float]:
    def med(f: Any) -> float:
        return float(np.median([f(s) for s in samples]))

    # Per request over the whole batch (WebKit clamps performance.now() to 1 ms).
    over = [(s["t_ready"] - s["batch_start"] - s["callback_sum"]) / s["batch"]
            for s in samples]
    return {
        "overhead": float(np.median(over)),
        "overhead_p90": float(np.percentile(over, 90)),
        "callback": med(lambda s: s["cb_end"] - s["cb_start"]),
        "req": med(lambda s: s["cb_start"] - s["t_req"]),
        "frame": med(lambda s: s["send"] - s["cb_end"]),
        "transfer": med(lambda s: s["t_recv"] - s["send"]),
        "decode": med(lambda s: s["t_ready"] - s["t_recv"]),
    }


def main() -> None:
    runs = load()
    lines = ["# Results", ""]
    lines.append(
        "Median overhead in ms (click → usable `Float32Array`, minus the Python "
        "callback), p90 in parentheses. `memcpy` is one plain copy of the samples "
        "in Python: the floor."
    )
    plot: dict[str, dict[str, list[tuple[int, float]]]] = {}
    for run in runs:
        by: dict[tuple[str, int], list[dict[str, float]]] = defaultdict(list)
        for s in run["samples"]:
            by[(s["variant"], s["n"])].append(s)
        variants = list(dict.fromkeys(v for v, _ in by))
        sizes = sorted({n for _, n in by})
        lines += ["", f"## {run['label']}", "", f"`{run['user_agent']}`", ""]
        if run.get("error"):
            lines += [f"**error:** `{run['error']}`", ""]
        lines.append("| variant | " + " | ".join(fmt_size(n) for n in sizes) + " |")
        lines.append("|---" * (len(sizes) + 1) + "|")
        floor = run["memcpy_floor_ms"]
        lines.append(
            "| *memcpy floor* | " + " | ".join(f"{floor[str(n)]:.2f}" for n in sizes) + " |"
        )
        plot[run["label"]] = {}
        for v in variants:
            cells = []
            for n in sizes:
                if (v, n) not in by:
                    cells.append("–")
                    continue
                st = stats(by[(v, n)])
                cells.append(f"{st['overhead']:.2f} ({st['overhead_p90']:.2f})")
                plot[run["label"]].setdefault(v, []).append((n, st["overhead"]))
            lines.append(f"| {v} | " + " | ".join(cells) + " |")

        # Stage breakdown at 4 MB (1M samples), the "a few seconds of audio" case.
        n = 1024 * 1024
        lines += [
            "",
            f"Stages at {fmt_size(n)} (medians, ms): request→callback, callback, "
            "callback→send (framing, sidecar hop, serialization), send→received, decode.",
            "",
            "| variant | req | callback | frame | transfer | decode |",
            "|---|---|---|---|---|---|",
        ]
        for v in variants:
            if (v, n) in by:
                st = stats(by[(v, n)])
                lines.append(
                    f"| {v} | {st['req']:.2f} | {st['callback']:.2f} | {st['frame']:.2f} "
                    f"| {st['transfer']:.2f} | {st['decode']:.2f} |"
                )
    (RESULTS / "summary.md").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    _plot(plot)


def _plot(plot: dict[str, dict[str, list[tuple[int, float]]]]) -> None:
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    fig, axes = plt.subplots(1, len(plot), figsize=(5 * len(plot), 4.5), sharey=True,
                             squeeze=False)
    names = list(dict.fromkeys(v for variants in plot.values() for v in variants))
    colors = {v: plt.get_cmap("tab10")(i % 10) for i, v in enumerate(names)}
    for ax, (label, variants) in zip(axes[0], plot.items()):
        for v, pts in variants.items():
            xs, ys = zip(*pts)
            ax.plot([x * 4 / (1 << 20) for x in xs], ys, marker="o", label=v,
                    color=colors[v],
                    linestyle="--" if "json" in v else "-")
        ax.set_xscale("log")
        ax.set_yscale("log")
        ax.set_title(label)
        ax.set_xlabel("payload (MB)")
        ax.grid(True, which="both", alpha=0.3)
        ax.legend(fontsize=7)
    axes[0][0].set_ylabel("overhead (ms, median)")
    fig.tight_layout()
    fig.savefig(RESULTS / "overhead.png", dpi=120)


if __name__ == "__main__":
    main()
