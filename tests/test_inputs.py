import numpy as np
import pytest

import picoapp as pa


def test_inputs_get_distinct_ids() -> None:
    a = pa.Slider("a", 0.0, 0.5, 1.0)
    b = pa.Checkbox("b")
    assert a._id != b._id


def test_write_bumps_the_version_only_on_a_change() -> None:
    slider = pa.Slider("a", 0.0, 0.5, 1.0)
    slider._write_ui_value(0.5)
    assert slider._version == 0
    slider._write_ui_value(0.75)
    assert (slider.value, slider._version) == (0.75, 1)


def test_slider_accepts_ints_from_the_ui() -> None:
    slider = pa.Slider("a", 0.0, 0.5, 1.0)
    slider._write_ui_value(1)
    assert slider.value == 1.0
    assert isinstance(slider.value, float)


def test_int_slider_and_checkbox_values() -> None:
    int_slider = pa.IntSlider("n", 0, 1, 10)
    checkbox = pa.Checkbox("c")
    int_slider._write_ui_value(7)
    checkbox._write_ui_value(True)
    assert int_slider.value == 7
    assert checkbox.value is True
    assert checkbox


def test_radio_value_is_written_by_index() -> None:
    radio = pa.Radio("r", ["a", "b", "c"])
    radio._write_ui_value(2)
    assert radio.value == "c"
    assert radio._index == 2


def test_radio_keeps_the_selected_index_of_equal_values() -> None:
    radio = pa.Radio("r", [1, 1.0, True])
    radio._write_ui_value(2)
    assert radio._index == 2


def test_radio_accepts_values_without_a_boolean_comparison() -> None:
    first, second = np.zeros(3), np.ones(3)
    radio = pa.Radio("r", [first, second])
    radio._write_ui_value(1)
    assert (radio.value is second, radio._index, radio._version) == (True, 1, 1)
    radio._write_ui_value(1)
    assert radio._version == 1


def test_radio_init_selects_the_index() -> None:
    radio = pa.Radio("r", ["a", "b", "c"], init="b")
    assert (radio.value, radio._index) == ("b", 1)


def test_write_rejects_a_mismatched_type() -> None:
    with pytest.raises(TypeError):
        pa.Checkbox("c")._write_ui_value(1.5)


def test_inputs_and_outputs_are_elements() -> None:
    assert isinstance(pa.Slider("a", 0.0, 0.5, 1.0), pa.Element)
    assert isinstance(pa.Plot([0.0], [0.0]), pa.Output)
    assert isinstance(pa.Plot([0.0], [0.0]), pa.Element)


def test_slider_set_clamps_by_default() -> None:
    s = pa.Slider("s", -50.0, -48.0, 50.0)
    s.value -= 5
    assert s.value == -50.0


def test_slider_set_without_clamp_raises_out_of_range() -> None:
    s = pa.Slider("s", -50.0, 0.0, 50.0)
    with pytest.raises(ValueError):
        s.set(60.0, clamp=False)
    assert s.value == 0.0


def test_int_slider_out_of_range_error_names_the_int_slider() -> None:
    s = pa.IntSlider("i", 0, 1, 10)
    with pytest.raises(ValueError, match=r"^IntSlider 'i' value 11 is outside"):
        s.set(11, clamp=False)


def test_slider_set_accepts_ints() -> None:
    s = pa.Slider("s", 0.0, 0.5, 10.0)
    s.value = 3
    assert s.value == 3.0
    assert isinstance(s.value, float)


def test_int_slider_set_requires_an_int() -> None:
    s = pa.IntSlider("i", 0, 1, 10)
    s.value = 12
    assert s.value == 10
    with pytest.raises(TypeError):
        s.set(1.5)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        s.set(True)


def test_set_equal_value_does_not_bump_the_version() -> None:
    c = pa.Checkbox("c", True)
    version = c._version
    c.value = True
    assert c._version == version
    c.value = False
    assert c._version == version + 1


def test_checkbox_set_requires_a_bool() -> None:
    c = pa.Checkbox("c")
    with pytest.raises(TypeError):
        c.set(1)  # type: ignore[arg-type]


def test_radio_set_selects_by_value() -> None:
    r = pa.Radio("r", ["a", "b", "c"])
    r.value = "c"
    assert (r.value, r._index) == ("c", 2)
    with pytest.raises(ValueError):
        r.set("x")


def test_radio_set_handles_values_without_a_boolean_comparison() -> None:
    a, b = np.zeros(3), np.ones(3)
    r = pa.Radio("r", [a, b])
    r.value = b
    assert r._index == 1
    # An equal copy has no bool comparison: only identity selects it.
    with pytest.raises(ValueError):
        r.set(np.zeros(3))


def test_slider_set_rejects_nan() -> None:
    s = pa.Slider("s", 0.0, 0.5, 1.0)
    with pytest.raises(ValueError, match="nan"):
        s.value = float("nan")
    assert s.value == 0.5
