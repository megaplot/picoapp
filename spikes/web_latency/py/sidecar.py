"""Python side of topology B: serves callback results to the spawned Tauri binary.

The binary connects to a Unix socket and sends requests (`<QI4x`: n, seq). Each
reply starts with `<ddQ` (cb_start, cb_end, nbytes), then either
- "socket": the raw samples follow on the socket, or
- "shm": the samples were copied into a shared memory block the binary has mapped.
"""

import os
import socket
import struct
import threading
from multiprocessing import shared_memory

import numpy as np

from callback import MAX_SAMPLES, timed_callback

REQUEST = struct.Struct("<QI4x")
REPLY = struct.Struct("<ddQ")


class SidecarHost:
    def __init__(self, path: str, hop: str) -> None:
        assert hop in ("socket", "shm")
        self.path = path
        self.hop = hop
        self.shm: shared_memory.SharedMemory | None = None
        if hop == "shm":
            self.shm = shared_memory.SharedMemory(create=True, size=MAX_SAMPLES * 4)
        self._listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        if os.path.exists(path):
            os.unlink(path)
        self._listener.bind(path)
        self._listener.listen()

    @property
    def shm_name(self) -> str:
        return self.shm.name if self.shm else ""

    def start(self) -> None:
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            conn, _ = self._listener.accept()
            threading.Thread(target=self._serve, args=(conn,), daemon=True).start()

    def _serve(self, conn: socket.socket) -> None:
        with conn:
            while True:
                req = _recv_exact(conn, REQUEST.size)
                if req is None:
                    return
                n, seq = REQUEST.unpack(req)
                samples, t0, t1 = timed_callback(n, seq)
                if self.shm is not None:
                    dst = np.ndarray(samples.shape, np.float32, buffer=self.shm.buf)
                    np.copyto(dst, samples)
                    conn.sendall(REPLY.pack(t0, t1, samples.nbytes))
                else:
                    conn.sendall(REPLY.pack(t0, t1, samples.nbytes))
                    conn.sendall(memoryview(samples).cast("B"))

    def close(self) -> None:
        self._listener.close()
        if self.shm is not None:
            self.shm.close()
            self.shm.unlink()


def _recv_exact(conn: socket.socket, size: int) -> bytes | None:
    buf = bytearray()
    while len(buf) < size:
        chunk = conn.recv(size - len(buf))
        if not chunk:
            return None
        buf += chunk
    return bytes(buf)
