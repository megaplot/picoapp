# Changelog

## 0.5.0

- Added `pa.Button` with an `on_click` handler for side effects and for writing input values (`slider.value -= 5`, `slider.set(x, clamp=False)`); sliders clamp written values into their range, and `merge_clicks=True` runs an idempotent handler once for clicks queued while busy
- The macOS wheels are built on GitHub's `macos-latest` runner, since the `macos-14` image they were built on was retired

## 0.4.1

- Audio plays on the system's default output device on Linux. The wheels no longer bundle libasound and libxkbcommon, which ignored the system's ALSA setup (e.g. PipeWire) and printed ALSA/xkbcommon errors. They now need the system's libasound2 and libxkbcommon-x11, which every Linux desktop has (`import picoapp` works without them, only `pa.run` needs them)
- Added `auto_play` to `pa.Audio`, which starts playback whenever the audio updates

## 0.4.0

- Replaced the `Inputs`/`Outputs`/`Reactive` API by a `view` function that arranges inputs and outputs in `pa.Row`/`pa.Column` layouts (breaking)
- Added `@pa.memoize` nodes with automatic dependency tracking: an input change re-runs only the nodes that read it, and each node updates its own part of the window
- Inputs keep their values while hidden, e.g. when switching between modes with different parameters
- Columns that don't fit the window scroll and show a scrollbar, including columns of plots, which were cut off before

## 0.3.1

- Bumped Rust dependencies (pyo3, rodio, gpui-kit and others) to their latest versions
- Added prebuilt wheels for Python 3.13 and 3.14 (previously installed by compiling from source)

## 0.3.0

- Migrated the UI from cushy to gpui-kit (native GPU-rendered UI)
- Added image output, including matplotlib figures
- Added matrix-plot output
- Bumped minimum supported macOS version

## 0.2.1

- Updated the cushy UI dependency

## 0.2.0

- Added checkbox and radio button inputs
- Added log-scale sliders and configurable decimal places for sliders
- Added initial (crude) audio output support
- Added dark mode
- Added initial window-size control

## 0.1.0

- Initial prototype: Python callbacks driving reactive sliders and a live-updating plot, UI built on cushy
- Support for nested reactive callbacks (a callback can itself return another reactive app)
- Basic packaging (maturin/PyO3) and release CI
