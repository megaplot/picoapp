//! Topology B: the Tauri binary that `py/run_bench.py --mode sidecar-*` spawns.
//!
//! Usage: webspike-sidecar MODE SOCKET_PATH SHM_NAME PYTHON_URL AUTORUN
//! (SHM_NAME empty for the socket hop, AUTORUN 0/1).

use std::sync::Arc;

use webspike::sidecar::SidecarSource;
use webspike::{run_app, Config};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, socket_path, shm_name, python_url, autorun] = args.as_slice() else {
        anyhow::bail!("usage: webspike-sidecar MODE SOCKET_PATH SHM_NAME PYTHON_URL AUTORUN");
    };
    let source = SidecarSource::connect(socket_path, shm_name)?;
    let config = Config {
        mode: mode.clone(),
        python_url: python_url.clone(),
        rust_url: String::new(),
        protocol_url: String::new(),
        autorun: autorun == "1",
    };
    run_app(Arc::new(source), config)
}
