use pyo3::prelude::*;

/// Pure-Rust description of a `Button`, sent to the UI thread. A button has
/// no value; its handler stays in Python and runs via `Engine.click`.
#[derive(Debug, Clone)]
pub struct ButtonSpec {
    pub name: String,
    /// Whether clicks queued while the worker is busy run the handler once.
    pub merge_clicks: bool,
}

impl<'a, 'py> FromPyObject<'a, 'py> for ButtonSpec {
    type Error = PyErr;

    fn extract(obj: Borrowed<'a, 'py, PyAny>) -> Result<Self, Self::Error> {
        let name: String = obj.getattr("_name")?.extract()?;
        let merge_clicks: bool = obj.getattr("_merge_clicks")?.extract()?;

        Ok(ButtonSpec { name, merge_clicks })
    }
}
