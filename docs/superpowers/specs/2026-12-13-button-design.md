# Button: design

Adds `pa.Button`: a clickable element whose `on_click` handler runs arbitrary Python. A handler can
do a side effect (save, print, export) and/or write input values (`offset.value -= 5`, "reset
all"), which then re-evaluate the nodes depending on them as usual.

Background: `ai/alternative_reactive_model.md` ("`has_changed` and `button.clicked`", "Input
writes (presets) and cycles") and the non-goals of
`docs/superpowers/specs/2026-10-08-reactive-nodes-design.md`, which reserved this feature.

## Intent

Picoapp apps explore algorithm parameters. Two things are not possible today:

- acting on the current state on request (save the current result, export a plot, print a
  summary), since every Python call happens because an input changed;
- changing inputs programmatically (step a value by ±5, reset to defaults, apply a preset), since
  `.value` is read-only.

Both should be possible with one interface. The handler itself may be cheap (it sets a few values
and the expensive work happens in the follow-up node re-evaluation) or expensive (a slow save).

## Goals

1. `pa.Button(name, on_click=fn)` that can be placed in a layout like an input.
2. Handlers may write input values; the written values show in the UI's widgets.
3. Per button, the user chooses whether clicks that queue up while picoapp is busy run the handler
   once per click (default) or once in total (`merge_clicks=True`, for idempotent handlers).
4. A running handler is visible in the UI, subtly (no flicker for fast handlers).
5. A handler exception is shown in the UI, and never printed.

## Non-goals

- "Compute on click" (a node that depends on a button and reads its parameters untracked, option B
  below). Possibly later, as a feature of its own.
- `on_change` handlers on other inputs.
- Running handlers concurrently with node evaluation, or cancelling a running handler.
- Writes from threads other than the worker (e.g. a user-spawned background thread). Unsupported;
  not detected.

## Anti-goals

- A handler write that the UI does not show (the slider stays put while its value changed).
- Losing or reordering clicks relative to other input changes: a handler must see the values the
  user set before clicking.
- Any output to stdout/stderr from picoapp itself.

## User-facing API: the approaches considered

### Option A: a button with a handler, side effects only

```py
import numpy as np
import picoapp as pa

freq = pa.Slider("freq", 0.1, 1.0, 10.0)

def save() -> None:
    xs = np.linspace(0, 10, 1000)
    np.save("signal.npy", np.sin(freq.value * xs))

save_button = pa.Button("Save", on_click=save)

def view() -> pa.Element:
    xs = np.linspace(0, 10, 1000)
    return pa.Row(
        pa.Column(freq, save_button),
        pa.Plot(xs, np.sin(freq.value * xs)),
    )

pa.run(view)
```

A click calls `save()`; the handler can read input values; nothing on screen changes because of it.

Limit: a handler that changes state cannot update the view:

```py
count = 0
def decrease() -> None:
    global count
    count -= 5   # picoapp can't see this: nothing re-runs
```

picoapp only re-runs `view`/nodes when an *input* changes; a plain Python variable is invisible to
it.

### Option C: handlers may set input values

```py
offset = pa.Slider("offset", -50.0, 0.0, 50.0)

def decrease() -> None:
    offset.value -= 5

minus_5 = pa.Button("−5", on_click=decrease)
```

The slider moves, and everything reading `offset` re-runs as usual. Presets and "reset all" are
handlers writing several inputs. Here separate clicks matter: three clicks must give −15.

### Option B: a click as a dependency of a node

```py
iterations = pa.IntSlider("iterations", 1, 100, 10_000)
run = pa.Button("Run")

@pa.memoize
def result() -> pa.Plot:
    run.clicks                                   # re-run on click
    n = pa.untracked(lambda: iterations.value)   # but not when the slider moves
    return pa.Plot(*slow_simulation(n))
```

No handler. The point is *when* an expensive node runs: set several sliders, then press "Run".

### Decision: C (which includes A)

A handler that writes no inputs is exactly option A, so C is a superset of A: one mechanism
(`on_click`) for both side effects and input writes, cheap or expensive handlers alike.

B was rejected:

- It can't do reset/presets: nodes must stay pure and may not write inputs, so a "reset" node
  could only compute different values while the sliders stay where they are.
- It is poor for side effects: a `save()` inside a node also runs on the first evaluation
  (`clicks == 0`), runs only while the node is visible, and breaks node purity.
- It needs `untracked`, which is awkward for Python users and a smell even in reactive frameworks.
- It mixes two concerns: memoized recomputation and event handling.

## Design

### Python API

```py
pa.Button(name: str, on_click: Callable[[], None], merge_clicks: bool = False)
```

- `Button` derives from `InputBase` (it has an `_id`, is registered in `_inputs_by_id`, and is
  placed in layouts like an input; duplicates in the visible tree are a slot error like any input),
  but not from `Input[T]`: it has no value and no `.value`. Exported from `__init__.py`.
- Writing has two forms on each concrete input (`Slider`, `IntSlider`, `Checkbox`, `Radio`):
  a `set` method and a `.value` property setter that is shorthand for `set(x)`:

  ```py
  offset.value -= 5                  # Slider/IntSlider: clamps into [min, max]
  offset.set(x)                      # same as `offset.value = x`
  offset.set(x, clamp=False)         # raises ValueError if out of range
  ```

  Assignment can't take keyword arguments, hence the method for the opt-out. The property is a
  one-line wrapper around `set`, so the two can't drift apart. `clamp` exists only on
  `Slider.set`/`IntSlider.set`; `Checkbox`/`Radio` have nothing to clamp.
  `Input[T_co]` is covariant, so neither setter nor `set` can live on the generic base without
  unsoundness; both are defined per class (typing details left to the builder; it must pass mypy
  without `# type: ignore` in user code, and `offset.value -= 5` must type-check).
- Write validation (raising `ValueError`/`TypeError`, which then becomes the handler's error):
  - `Slider`/`IntSlider`: clamped into `[min, max]` by default (friendly for ±step buttons), or
    `ValueError` with `clamp=False`. `IntSlider` requires an `int`; `Slider` accepts
    `int`/`float`. A wrong type always raises.
  - `Checkbox`: a `bool`.
  - `Radio`: one of `values`; the index is found by identity first, then by `==` (so numpy arrays
    and `1`/`1.0`/`True` don't misbehave; exact rule left to the builder, consistent with the
    index-based comparison in `Radio._write_ui_value`).
  - Writing an equal value is a no-op (no version bump), as for UI writes.
- Where writes are allowed: anywhere except while a node evaluates (`_tracking.stack` non-empty),
  where it raises `RuntimeError("input values can only be written outside of nodes, e.g. in an
  on_click handler")`. So module-level setup code before `pa.run` may write too.
- Handlers run with an empty tracking stack, so reads in a handler are untracked. A handler may
  call memoized nodes (e.g. `np.save("r.npy", result())`); they use and fill the same cache.

### Engine (`_engine.py`)

New `Engine.click(button_id) -> str | None`: looks the button up in `_inputs_by_id`, calls its
handler, and returns `None` or the formatted error (`_format_error`, the same formatting as slot
errors). A button that no longer exists is ignored. A click on a button that is currently not
visible still runs its handler (the user did click it). Writes the handler made before raising are
kept (no rollback).

After a click, the worker needs the values the handler wrote, so the UI can update its widgets:
`Engine` records written inputs during the handler (e.g. via a hook in the setter, or by comparing
versions of the visible inputs before/after) and `click` returns them, as
`(error_or_none, [(input_id, raw_value), ...])` with raw values in the same encoding the UI sends
(float, int, bool, index). Exact shape left to the builder.

### Worker (`src/worker.rs`)

The channel carries an ordered event enum instead of `InputChange`:

```rust
pub enum UiEvent {
    Change(InputChange),
    Click(InputId),
}
```

- Order is preserved: a drained batch is processed as segments. Consecutive `Change`s are coalesced
  as today (latest value per input) and applied with `set_values`; each `Click` is run in place,
  so a handler sees every change the user made before clicking.
- `merge_clicks`: the worker learns it from the spec (see below) or the UI sends it with the click
  (builder's choice). Within one drained batch, repeated clicks of a merging button collapse into
  one, at the position of the last of them (so an idempotent handler sees the newest values). Clicks are never merged across a handler run: a
  click arriving while the handler runs causes one more run.
- Running a handler is a step of its own in the round: before it, the worker sends
  `WorkerMessage::HandlerRunning(InputId)`; after it,
  `WorkerMessage::HandlerDone { button, error: Option<String>, written: Vec<(InputId,
  InputValue)> }`. Then the round continues with the stale set as usual.
- Steps are not interruptible: a click while a slow node evaluates runs after that step. A slow
  handler likewise delays node evaluation. Accepted (single worker thread).

### UI (`src/ui/`)

- `InputSpec::Button(ButtonSpec { name, merge_clicks })` in `src/inputs/` (new `button.rs`), added
  to the class-name lists in `src/view_tree.rs` and the matches in `app_view.rs`. It has no
  `InputValue`; `InputSpec::value` must handle that (e.g. return `Option`, builder's choice).
- Rendered with gpui-kit's `Button`, full sidebar width, natural height (a compact element, like
  other inputs). A click sends `UiEvent::Click`.
- Busy: on `HandlerRunning`, the button gets a `busy_since`; after `BUSY_DELAY` (the 150 ms used
  for slots) it shows a subtle indicator (dimmed label or a small spinner, builder's/visual QA's
  choice). Cleared on `HandlerDone`. The button stays clickable while busy (clicks queue).
- Error: `HandlerDone.error` shows a compact error card directly below the button (reusing
  `style::error_card`), kept until the next run of that handler finishes without error.
- Written values: for each `(input, value)` in `HandlerDone.written` with a visible widget, the
  widget is set to the value and the "last reported value" is updated, so `on_input_changed`
  doesn't echo it back. If the user drags that slider while the handler runs, the handler's write
  is applied and the next drag event wins.

### Example and docs

- New `examples/example_button.py`: a slider with "−5"/"+5" buttons, a "Reset" button writing
  several inputs, and a "Save" button with a deliberately slow handler (`time.sleep`) to show the
  busy indicator, plus one handler that raises on some condition.
- `CLAUDE.md`'s "Adding a new input type" list stays valid; mention the handler/write path in the
  architecture section.
- `CHANGELOG.md`: minor bump, one bullet.

## Testing

- Python unit tests: setter/`set` validation, clamping and `clamp=False`, no-op on equal value; writing inside a node raises;
  `Engine.click` runs the handler, returns errors and written values, ignores unknown ids; a handler
  write makes depending visible slots stale.
- Rust unit tests: segmenting/coalescing of `UiEvent` batches (order kept, `merge_clicks`
  collapsing within a batch); worker sends `HandlerRunning`/`HandlerDone` around a click.
- Headless UI QA (`scripts/qa/`, X11 path): clicking "−5" three times moves the slider by 15 and
  updates the plot; the slow handler shows the busy indicator; the raising handler shows its error
  card.

## Left to the builder

- Exact typing of the setters/`set` and of `Engine.click`'s return value.
- How the engine collects written values.
- Whether `merge_clicks` travels in the click event or is looked up by the worker.
- The look of the busy indicator (checked in visual QA).
