//! Topology B: samples come from the Python parent process (py/sidecar.py) over a
//! Unix socket, either inline on the socket or via a shared memory block.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Mutex;

use anyhow::Context;
use memmap2::Mmap;

use crate::{Frame, Source};

pub enum Hop {
    Socket,
    Shm(Mmap),
}

pub struct SidecarSource {
    conn: Mutex<UnixStream>,
    hop: Hop,
}

impl SidecarSource {
    /// `shm_name`: the Python `SharedMemory` name (a file in /dev/shm on Linux), or
    /// empty for the socket hop.
    pub fn connect(socket_path: &str, shm_name: &str) -> anyhow::Result<Self> {
        let conn = UnixStream::connect(socket_path).context("connecting to Python")?;
        let hop = if shm_name.is_empty() {
            Hop::Socket
        } else {
            let file = std::fs::File::open(format!("/dev/shm/{shm_name}"))?;
            // SAFETY: Python only writes the block while we wait for its reply.
            Hop::Shm(unsafe { Mmap::map(&file)? })
        };
        Ok(Self {
            conn: Mutex::new(conn),
            hop,
        })
    }
}

impl Source for SidecarSource {
    fn fetch(&self, n: usize, seq: u32) -> anyhow::Result<Frame> {
        let mut conn = self.conn.lock().unwrap();
        let mut req = [0u8; 16];
        req[0..8].copy_from_slice(&(n as u64).to_le_bytes());
        req[8..12].copy_from_slice(&seq.to_le_bytes());
        conn.write_all(&req)?;

        let mut reply = [0u8; 24];
        conn.read_exact(&mut reply)?;
        let f = |at: usize| f64::from_le_bytes(reply[at..at + 8].try_into().unwrap());
        let nbytes = u64::from_le_bytes(reply[16..24].try_into().unwrap()) as usize;
        anyhow::ensure!(nbytes == n * 4, "expected {} bytes, got {nbytes}", n * 4);

        let mut frame = Frame::new(seq, n, f(0), f(8));
        match &self.hop {
            Hop::Socket => conn.read_exact(frame.samples_mut())?,
            Hop::Shm(map) => frame.samples_mut().copy_from_slice(&map[..nbytes]),
        }
        Ok(frame)
    }
}
