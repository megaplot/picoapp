from __future__ import annotations

import math
import weakref
from collections.abc import Callable, Sequence
from typing import Generic, TypeVar, cast

from . import _tracking
from ._types_element import Element

T = TypeVar("T")
T_co = TypeVar("T_co", covariant=True)

# All live inputs by id, so the engine can write values the UI sends back.
_inputs_by_id: weakref.WeakValueDictionary[int, InputBase] = (
    weakref.WeakValueDictionary()
)


def _check_writable() -> None:
    if _tracking.stack.get():
        raise RuntimeError(
            "input values can only be written outside of nodes, "
            "e.g. in an on_click handler"
        )


class InputBase(Element):
    """Non-generic base of all inputs, e.g. for `list[pa.InputBase]`."""

    def __init__(self) -> None:
        self._id = _tracking.next_id()
        self._version = 0
        _inputs_by_id[self._id] = self

    def _write_ui_value(self, raw: object) -> None:
        """Writes a value sent by the UI; bumps the version if it differs."""
        raise NotImplementedError()


class Input(InputBase, Generic[T_co]):
    def __init__(self, value: T_co) -> None:
        super().__init__()
        self._value = value

    @property
    def value(self) -> T_co:
        _tracking.record_read(self)
        return self._value

    def _write_ui_value(self, raw: object) -> None:
        value = self._decode(raw)
        if value != self._value:
            self._set_value(value)

    def _write(self, value: T_co) -> None:  # type: ignore[misc]
        """Writes a validated value from user code; no-op if it is equal."""
        _check_writable()
        if value != self._value:
            self._set_value(value)

    def _set_value(self, value: T_co) -> None:  # type: ignore[misc]
        self._value = value
        self._version += 1
        _tracking.bump_epoch()

    def _decode(self, raw: object) -> T_co:
        """Converts the UI's raw value (float, int, bool or index) to `T_co`."""
        raise NotImplementedError()


class Slider(Input[float]):
    def __init__(
        self,
        name: str,
        min: float,
        init: float,
        max: float,
        log: bool = False,
        decimal_places: int | None = None,
    ) -> None:
        if not (min <= init <= max):
            raise ValueError(f"Slider {min=}/{init=}/{max=} must be monotonous.")
        if log and not (min > 0 and init > 0 and max > 0):
            raise ValueError(
                f"For a logarithmic slider, {min=}/{init=}/{max=} must be positive."
            )
        super().__init__(init)
        self._name = name
        self._min = min
        self._max = max
        self._log = log
        self._decimal_places = decimal_places

    @property
    def name(self) -> str:
        return self._name

    @property
    def min(self) -> float:
        return self._min

    @property
    def max(self) -> float:
        return self._max

    @property
    def value(self) -> float:
        return super().value

    @value.setter
    def value(self, value: float) -> None:
        self.set(value)

    def set(self, value: float, *, clamp: bool = True) -> None:
        """Sets the value; clamps it into `[min, max]`, or raises if `clamp=False`."""
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise TypeError(
                f"Slider {self._name!r} value must be a number, got {value!r}"
            )
        if math.isnan(value):
            # NaN compares false to everything and would clamp to `max`.
            raise ValueError(f"Slider {self._name!r} value must not be nan")
        self._write(float(_clamped(self._name, value, self._min, self._max, clamp)))

    def _decode(self, raw: object) -> float:
        if not isinstance(raw, (int, float)):
            raise TypeError(f"Slider value must be a number, got {raw!r}")
        return float(raw)


class IntSlider(Input[int]):
    def __init__(self, name: str, min: int, init: int, max: int) -> None:
        if not (min <= init <= max):
            raise ValueError(f"Slider {min=}/{init=}/{max=} must be monotonous.")
        super().__init__(init)
        self._name = name
        self._min = min
        self._max = max

    @property
    def name(self) -> str:
        return self._name

    @property
    def min(self) -> int:
        return self._min

    @property
    def max(self) -> int:
        return self._max

    @property
    def value(self) -> int:
        return super().value

    @value.setter
    def value(self, value: int) -> None:
        self.set(value)

    def set(self, value: int, *, clamp: bool = True) -> None:
        """Sets the value; clamps it into `[min, max]`, or raises if `clamp=False`."""
        if isinstance(value, bool) or not isinstance(value, int):
            raise TypeError(
                f"IntSlider {self._name!r} value must be an int, got {value!r}"
            )
        self._write(_clamped(self._name, value, self._min, self._max, clamp))

    def _decode(self, raw: object) -> int:
        if not isinstance(raw, int):
            raise TypeError(f"IntSlider value must be an int, got {raw!r}")
        return raw


class Checkbox(Input[bool]):
    def __init__(self, name: str, init: bool = False) -> None:
        super().__init__(init)
        self._name = name

    def __bool__(self) -> bool:
        return self.value

    @property
    def value(self) -> bool:
        return super().value

    @value.setter
    def value(self, value: bool) -> None:
        self.set(value)

    def set(self, value: bool) -> None:
        if not isinstance(value, bool):
            raise TypeError(
                f"Checkbox {self._name!r} value must be a bool, got {value!r}"
            )
        self._write(value)

    def _decode(self, raw: object) -> bool:
        if not isinstance(raw, bool):
            raise TypeError(f"Checkbox value must be a bool, got {raw!r}")
        return raw


class Radio(Input[T]):
    def __init__(self, name: str, values: Sequence[T], init: T | None = None) -> None:
        if len(values) == 0:
            raise ValueError("Radio values must not be empty")
        index = 0 if init is None else values.index(init)
        super().__init__(values[index])
        self._name = name
        self._values = values
        self._index = index

    @property
    def value(self) -> T:
        return super().value

    @value.setter
    def value(self, value: T) -> None:
        self.set(value)

    def set(self, value: T) -> None:
        """Selects `value`, which must be one of `values`."""
        _check_writable()
        index = _find_index(self._values, value)
        if index is None:
            raise ValueError(f"Radio {self._name!r} has no value {value!r}")
        if index != self._index:
            self._index = index
            self._set_value(self._values[index])

    def _write_ui_value(self, raw: object) -> None:
        # Compares indices, not values: values may compare equal (`1`, `1.0`,
        # `True`), or compare without a bool result (numpy arrays).
        value = self._decode(raw)
        if raw != self._index:
            self._index = cast(int, raw)
            self._set_value(value)

    def _decode(self, raw: object) -> T:
        if not isinstance(raw, int):
            raise TypeError(f"Radio value must be an index, got {raw!r}")
        return self._values[raw]


class Button(InputBase):
    """A button running `on_click` when clicked.

    The handler may do side effects and write input values (e.g.
    `offset.value -= 5`). With `merge_clicks=True`, clicks that queue up while
    picoapp is busy run the handler only once, for idempotent handlers.
    """

    def __init__(
        self, name: str, on_click: Callable[[], None], merge_clicks: bool = False
    ) -> None:
        super().__init__()
        self._name = name
        self._on_click = on_click
        self._merge_clicks = merge_clicks

    @property
    def name(self) -> str:
        return self._name

    def _write_ui_value(self, raw: object) -> None:
        raise TypeError(f"Button {self._name!r} has no value, got {raw!r}")


def _clamped(name: str, value: T, min: T, max: T, clamp: bool) -> T:
    if min <= value <= max:  # type: ignore[operator]
        return value
    if not clamp:
        raise ValueError(f"Slider {name!r} value {value!r} is outside [{min}, {max}]")
    return min if value < min else max  # type: ignore[operator]


def _find_index(values: Sequence[T], value: T) -> int | None:
    """The index of `value` in `values`: by identity first, then by equality.

    Values may compare without a bool result (numpy arrays); those entries only
    match by identity or by an equality that reduces to a bool.
    """
    for i, candidate in enumerate(values):
        if candidate is value:
            return i
    for i, candidate in enumerate(values):
        try:
            if bool(candidate == value):
                return i
        except (TypeError, ValueError):
            continue
    return None
