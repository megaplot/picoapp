"""The "user callback" and the framing every transport shares.

Wire format (see frontend/src/lib/protocol.ts): a 64-byte little-endian header
followed by the raw float32 samples.
"""

import struct
import time

import numpy as np
import numpy.typing as npt

MAX_SAMPLES = 16 * 1024 * 1024  # 64 MB of float32
HEADER_BYTES = 64
MAGIC = 0x50494B4F
_HEADER = struct.Struct("<IIdddd24x")
assert _HEADER.size == HEADER_BYTES

# Precomputed so the callback costs one memcpy, not an RNG run: the benchmark is
# about getting a fresh array to the UI, the callback cost is reported separately.
_BASE = np.random.default_rng(0).standard_normal(MAX_SAMPLES, dtype=np.float32)


def callback(n: int, seq: int) -> npt.NDArray[np.float32]:
    """Stands in for a picoapp user callback producing e.g. audio samples."""
    samples = _BASE[:n].copy()
    samples[0] = seq  # marker so the UI can check it got *this* response
    return samples


def now_ms() -> float:
    return time.time_ns() / 1e6


def timed_callback(n: int, seq: int) -> tuple[npt.NDArray[np.float32], float, float]:
    if not 0 < n <= MAX_SAMPLES:
        raise ValueError(f"n must be in (0, {MAX_SAMPLES}], got {n}")
    t0 = now_ms()
    samples = callback(n, seq)
    t1 = now_ms()
    return samples, t0, t1


def pack_header(seq: int, n: int, cb_start: float, cb_end: float, send: float) -> bytes:
    return _HEADER.pack(MAGIC, seq, float(n), cb_start, cb_end, send)


def frame(seq: int, samples: npt.NDArray[np.float32], t0: float, t1: float) -> bytearray:
    """Header + samples in one buffer (one copy of the samples), send time stamped last."""
    buf = bytearray(HEADER_BYTES + samples.nbytes)
    buf[HEADER_BYTES:] = memoryview(samples).cast("B")
    buf[:HEADER_BYTES] = pack_header(seq, samples.size, t0, t1, now_ms())
    return buf


def memcpy_floor_ms(n: int, reps: int = 20) -> float:
    """Median time of one plain copy of n float32 samples: the floor of any transport."""
    src = _BASE[:n]
    dst = np.empty_like(src)
    times = []
    for _ in range(reps):
        t0 = time.perf_counter_ns()
        np.copyto(dst, src)
        times.append((time.perf_counter_ns() - t0) / 1e6)
    return float(np.median(times))
