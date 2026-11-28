//! Topology A: the cdylib as Python extension `_webspike`; Tauri runs inside the
//! Python process (on its main thread, like picoapp's gpui UI), samples come from a
//! Python callable via the buffer protocol.

use std::sync::Arc;

use pyo3::buffer::PyBuffer;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;

use crate::{run_app, Config, Frame, Source};

struct PySource {
    /// `serve(n, seq) -> (float32 ndarray, cb_start_ms, cb_end_ms)`
    serve: Py<PyAny>,
}

impl Source for PySource {
    fn fetch(&self, n: usize, seq: u32) -> anyhow::Result<Frame> {
        Python::attach(|py| {
            let (samples, t0, t1): (Bound<'_, PyAny>, f64, f64) =
                self.serve.call1(py, (n, seq))?.extract(py)?;
            let buf = PyBuffer::<f32>::get(&samples)?;
            anyhow::ensure!(buf.is_c_contiguous(), "samples must be C-contiguous");
            anyhow::ensure!(buf.item_count() == n, "expected {n} samples");
            let mut frame = Frame::new(seq, n, t0, t1);
            // SAFETY: contiguous buffer of item_count f32, held alive by `buf`.
            let bytes =
                unsafe { std::slice::from_raw_parts(buf.buf_ptr() as *const u8, n * 4) };
            frame.samples_mut().copy_from_slice(bytes);
            Ok(frame)
        })
    }
}

#[pyfunction]
fn run(py: Python<'_>, serve: Py<PyAny>, mode: String, python_url: String, autorun: bool) -> PyResult<()> {
    let config = Config {
        mode,
        python_url,
        rust_url: String::new(),
        protocol_url: String::new(),
        autorun,
    };
    let source = Arc::new(PySource { serve });
    py.detach(|| run_app(source, config))
        .map_err(|e| PyRuntimeError::new_err(format!("{e:#}")))
}

#[pymodule]
fn _webspike(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(run, m)?)
}
