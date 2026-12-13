import tempfile
import time
from pathlib import Path

import numpy as np

import picoapp as pa

offset = pa.Slider("offset", -50.0, 0.0, 50.0)
negate = pa.Checkbox("negate")


# Handlers may write input values; the nodes reading them re-run as usual.
# Sliders clamp written values into their range: "−5" at −48 goes to −50.
def decrease() -> None:
    offset.value -= 5


def increase() -> None:
    offset.value += 5


def reset() -> None:
    offset.value = 0.0
    negate.value = False


xs = np.linspace(-10.0, 10.0, 200)


@pa.memoize
def curve() -> list[float]:
    ys = xs**2 / 2 + offset.value
    return list(-ys if negate.value else ys)


plot = curve.map(lambda ys: pa.Plot(xs, ys, y_limits=(-100, 100)))


# A slow, idempotent side effect: clicks queued while it runs merge into one
# run, and the button shows a spinner while it is busy. Handlers may call
# memoized nodes; they share the nodes' cache.
def save() -> None:
    time.sleep(1.0)
    np.save(Path(tempfile.gettempdir()) / "picoapp_example_button.npy", curve())


def fail() -> None:
    raise RuntimeError("example failure")


minus_5 = pa.Button("−5", on_click=decrease)
plus_5 = pa.Button("+5", on_click=increase)
reset_button = pa.Button("Reset", on_click=reset)
save_button = pa.Button("Save (slow)", on_click=save, merge_clicks=True)
fail_button = pa.Button("Fail", on_click=fail)


def view() -> pa.Element:
    return pa.Row(
        pa.Column(
            offset, minus_5, plus_5, negate, reset_button, save_button, fail_button
        ),
        plot,
    )


pa.run(view)
