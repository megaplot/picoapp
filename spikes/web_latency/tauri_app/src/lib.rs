//! Tauri side of the spike: every variant where Rust hands the data to the webview
//! (variant group 1). Where the samples come from is a [`Source`]: Python in this
//! process (topology A, `python.rs`) or a Python parent process (topology B,
//! `sidecar.rs`).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State as AxState};
use axum::response::{IntoResponse, Response as AxResponse};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody, Response};
use tauri::State;

#[cfg(feature = "python")]
mod python;
pub mod sidecar;

// Wire format, see frontend/src/lib/protocol.ts.
pub const HEADER_BYTES: usize = 64;
const MAGIC: u32 = 0x50494b4f;

pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as f64
        / 1e6
}

/// A framed buffer: header (send time not yet stamped) + samples.
pub struct Frame(pub Vec<u8>);

impl Frame {
    /// Allocates the frame; the caller fills `samples_mut` (the only copy of the samples).
    pub fn new(seq: u32, n: usize, cb_start: f64, cb_end: f64) -> Self {
        let mut buf = vec![0u8; HEADER_BYTES + n * 4];
        buf[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        buf[4..8].copy_from_slice(&seq.to_le_bytes());
        buf[8..16].copy_from_slice(&(n as f64).to_le_bytes());
        buf[16..24].copy_from_slice(&cb_start.to_le_bytes());
        buf[24..32].copy_from_slice(&cb_end.to_le_bytes());
        Frame(buf)
    }

    pub fn samples_mut(&mut self) -> &mut [u8] {
        &mut self.0[HEADER_BYTES..]
    }

    fn field(&self, at: usize) -> f64 {
        f64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }

    /// Stamps the send time and gives up the buffer.
    fn stamped(mut self) -> Vec<u8> {
        self.0[32..40].copy_from_slice(&now_ms().to_le_bytes());
        self.0
    }

    /// The JSON baseline: `{"meta": {...}, "data": [...]}` with send time stamped after
    /// serialization (like the Python JSON variants).
    fn to_json(&self) -> String {
        #[derive(Serialize)]
        struct Meta {
            seq: u32,
            cb_start_ms: f64,
            cb_end_ms: f64,
            send_ms: f64,
        }
        #[derive(Serialize)]
        struct Payload<'a> {
            meta: Meta,
            data: &'a [f32],
        }
        let samples: Vec<f32> = self.0[HEADER_BYTES..]
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        let payload = Payload {
            meta: Meta {
                seq: u32::from_le_bytes(self.0[4..8].try_into().unwrap()),
                cb_start_ms: self.field(16),
                cb_end_ms: self.field(24),
                send_ms: 0.0,
            },
            data: &samples,
        };
        let json = serde_json::to_string(&payload).unwrap();
        json.replacen(
            "\"send_ms\":0.0",
            &format!("\"send_ms\":{}", now_ms()),
            1,
        )
    }
}

/// Where the samples come from. Called from worker threads, one request at a time.
pub trait Source: Send + Sync + 'static {
    fn fetch(&self, n: usize, seq: u32) -> anyhow::Result<Frame>;
}

#[derive(Clone, Serialize)]
pub struct Config {
    pub mode: String,
    pub python_url: String,
    pub rust_url: String,
    pub protocol_url: String,
    pub autorun: bool,
}

struct AppState {
    source: Arc<dyn Source>,
    config: Config,
}

async fn fetch_blocking(source: Arc<dyn Source>, n: usize, seq: u32) -> Result<Frame, String> {
    tauri::async_runtime::spawn_blocking(move || source.fetch(n, seq))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> Config {
    state.config.clone()
}

#[tauri::command]
async fn fetch_json(state: State<'_, AppState>, n: usize, seq: u32) -> Result<Response, String> {
    let frame = fetch_blocking(state.source.clone(), n, seq).await?;
    Ok(Response::new(InvokeResponseBody::Json(frame.to_json())))
}

#[tauri::command]
async fn fetch_raw(state: State<'_, AppState>, n: usize, seq: u32) -> Result<Response, String> {
    let frame = fetch_blocking(state.source.clone(), n, seq).await?;
    Ok(Response::new(frame.stamped()))
}

#[tauri::command]
async fn fetch_channel(
    state: State<'_, AppState>,
    n: usize,
    seq: u32,
    on_data: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let frame = fetch_blocking(state.source.clone(), n, seq).await?;
    on_data
        .send(InvokeResponseBody::Raw(frame.stamped()))
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct DataQuery {
    n: usize,
    seq: u32,
}

fn parse_query(query: Option<&str>) -> Option<DataQuery> {
    let (mut n, mut seq) = (None, None);
    for pair in query?.split('&') {
        match pair.split_once('=')? {
            ("n", v) => n = v.parse().ok(),
            ("seq", v) => seq = v.parse().ok(),
            _ => {}
        }
    }
    Some(DataQuery { n: n?, seq: seq? })
}

// --- Rust HTTP + WebSocket server (variants rust-http, rust-ws) ---

async fn http_data(
    AxState(source): AxState<Arc<dyn Source>>,
    Query(q): Query<DataQuery>,
) -> AxResponse {
    match fetch_blocking(source, q.n, q.seq).await {
        Ok(frame) => (
            [
                ("Access-Control-Allow-Origin", "*"),
                ("Content-Type", "application/octet-stream"),
            ],
            frame.stamped(),
        )
            .into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn ws_upgrade(AxState(source): AxState<Arc<dyn Source>>, ws: WebSocketUpgrade) -> AxResponse {
    ws.max_message_size(usize::MAX)
        .max_frame_size(usize::MAX)
        .on_upgrade(move |socket| ws_loop(socket, source))
}

#[derive(Deserialize)]
struct WsRequest {
    n: usize,
    seq: u32,
}

async fn ws_loop(mut socket: WebSocket, source: Arc<dyn Source>) {
    while let Some(Ok(msg)) = socket.recv().await {
        let Message::Text(text) = msg else { break };
        let Ok(req) = serde_json::from_str::<WsRequest>(&text) else { break };
        let Ok(frame) = fetch_blocking(source.clone(), req.n, req.seq).await else { break };
        if socket.send(Message::Binary(frame.stamped().into())).await.is_err() {
            break;
        }
    }
}

fn start_rust_server(source: Arc<dyn Source>) -> anyhow::Result<String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let url = format!("http://{}", listener.local_addr()?);
    let router = axum::Router::new()
        .route("/data", get(http_data))
        .route("/ws", get(ws_upgrade))
        .with_state(source);
    tauri::async_runtime::spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        axum::serve(listener, router).await.unwrap();
    });
    Ok(url)
}

/// Runs the Tauri app until its window closes (Tauri then exits the process).
pub fn run_app(source: Arc<dyn Source>, mut config: Config) -> anyhow::Result<()> {
    config.rust_url = start_rust_server(source.clone())?;
    // Tauri serves custom schemes as `<scheme>://localhost` except on Windows/Android.
    config.protocol_url = if cfg!(windows) {
        "http://spike.localhost".into()
    } else {
        "spike://localhost".into()
    };

    let protocol_source = source.clone();
    tauri::Builder::default()
        .manage(AppState { source, config })
        .invoke_handler(tauri::generate_handler![get_config, fetch_json, fetch_raw, fetch_channel])
        .register_asynchronous_uri_scheme_protocol("spike", move |_ctx, request, responder| {
            let source = protocol_source.clone();
            let query = parse_query(request.uri().query());
            tauri::async_runtime::spawn(async move {
                let builder = tauri::http::Response::builder()
                    .header("Access-Control-Allow-Origin", "*");
                let response = match query {
                    None => builder.status(400).body(b"bad query".to_vec()),
                    Some(q) => match fetch_blocking(source, q.n, q.seq).await {
                        Ok(frame) => builder
                            .header("Content-Type", "application/octet-stream")
                            .body(frame.stamped()),
                        Err(e) => builder.status(500).body(e.into_bytes()),
                    },
                };
                responder.respond(response.unwrap());
            });
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
