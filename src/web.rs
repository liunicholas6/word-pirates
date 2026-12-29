//! HTTP and WebSocket front door.

use axum::{Json, Router};
use axum::extract::{Query, State};
use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use crate::added_words::MAX_TEXT;
use crate::protocol::{ClientMsg, ErrorKind, ServerMsg};
use crate::room::{send, Address, Cmd, Harbor, RoomHandle, Seat};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

static FILES: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/web/dist");

pub struct App {
    pub harbor: Arc<Harbor>,
    /// Address of this machine on the local network.
    pub lan_url: Option<String>,
    /// Address of the tunnel, once it is up.
    pub public_url: RwLock<Option<String>>,
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/ws", get(socket))
        .route("/api/info", get(info))
        .route("/api/qr.svg", get(qr))
        .fallback(file)
        .with_state(app)
}

async fn info(State(app): State<Arc<App>>) -> impl IntoResponse {
    let public = app.public_url.read().unwrap().clone();
    let body = Json(serde_json::json!({ "lan_url": app.lan_url, "public_url": public }));
    ([(header::CACHE_CONTROL, "no-store")], body)
}

#[derive(Deserialize)]
struct QrQuery {
    text: String,
}

async fn qr(Query(q): Query<QrQuery>) -> Response {
    let code = match qrcode::QrCode::new(q.text.as_bytes()) {
        Ok(code) if q.text.len() <= 200 => code,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let svg = code.render::<qrcode::render::svg::Color>().min_dimensions(200, 200).build();
    ([(header::CONTENT_TYPE, "image/svg+xml")], svg).into_response()
}

async fn file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let Some(f) = FILES.get_file(path) else { return (StatusCode::NOT_FOUND, "Not found").into_response() };
    let kind = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        Some("png") => "image/png",
        Some("webmanifest") => "application/manifest+json",
        _ => "application/octet-stream",
    };
    let cache = if kind == "font/woff2" { "public, max-age=2592000" } else { "no-cache" };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, cache)], f.contents()).into_response()
}

// ---------------------------------------------------------------------------- sockets

/// In bytes. Enough for a list of `MAX_TEXT` characters, however they're written in JSON.
const MAX_MESSAGE: usize = 6 * MAX_TEXT + 1024;
const PING_EVERY: Duration = Duration::from_secs(10);
const SILENT_FOR: Duration = Duration::from_secs(30);

async fn socket(ws: WebSocketUpgrade, headers: HeaderMap, State(app): State<Arc<App>>) -> Response {
    let address = address(&headers);
    ws.max_message_size(MAX_MESSAGE).on_upgrade(move |ws| connection(ws, app, address))
}

/// The address a request came from, according to Cloudflare. It stands in front of both Render and the
/// tunnel, so the connection itself only shows a proxy's address. On a home network nobody says.
fn address(headers: &HeaderMap) -> Option<Address> {
    let ip = headers.get("cf-connecting-ip")?.to_str().ok()?.parse().ok()?;
    Some(Address(ip))
}

async fn connection(ws: WebSocket, app: Arc<App>, address: Option<Address>) {
    let (mut sink, mut stream) = ws.split();
    let (out, mut outbox) = mpsc::channel::<Utf8Bytes>(64);

    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(PING_EVERY);
        loop {
            let msg = tokio::select! {
                text = outbox.recv() => match text {
                    Some(text) => Message::Text(text),
                    None => break,
                },
                _ = ping.tick() => Message::Ping(Default::default()),
            };
            if sink.send(msg).await.is_err() {
                return;
            }
        }
        let _ = sink.close().await;
    });

    let mut seat: Option<(RoomHandle, Seat)> = None;
    let mut allowance = Allowance::new();
    while let Ok(Some(Ok(msg))) = tokio::time::timeout(SILENT_FOR, stream.next()).await {
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        if !allowance.spend() {
            break;
        }
        let Ok(msg) = serde_json::from_str::<ClientMsg>(&text) else {
            send(&out, &ServerMsg::Error { error: ErrorKind::BadMessage });
            continue;
        };
        match (&seat, msg) {
            (None, msg) => match enter(&app.harbor, address, msg, &out).await {
                Ok(s) => seat = Some(s),
                Err(error) => {
                    // Guessing room codes gets slow.
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    send(&out, &ServerMsg::Error { error });
                }
            },
            (Some((room, s)), msg) => {
                let leaving = matches!(msg, ClientMsg::Leave);
                if room.tx.send(Cmd::Msg { seat: *s, msg }).await.is_err() || leaving {
                    break;
                }
            }
        }
    }
    if let Some((room, seat)) = seat {
        let _ = room.tx.send(Cmd::Gone { seat }).await;
    }
    drop(out);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
}

async fn enter(
    harbor: &Arc<Harbor>,
    address: Option<Address>,
    msg: ClientMsg,
    out: &mpsc::Sender<Utf8Bytes>,
) -> Result<(RoomHandle, Seat), ErrorKind> {
    let (room, name, token, lesson) = match msg {
        ClientMsg::Create { name } => (harbor.open(address)?, name, None, None),
        ClientMsg::Learn { name, lesson } => (harbor.open(address)?, name, None, Some(lesson)),
        ClientMsg::Join { code, name, token } => (harbor.find(&code).ok_or(ErrorKind::NoSuchRoom)?, name, token, None),
        _ => return Err(ErrorKind::BadMessage),
    };
    let (reply, answer) = oneshot::channel();
    let join = Cmd::Join { name, token, lesson, out: out.clone(), reply };
    room.tx.send(join).await.map_err(|_| ErrorKind::NoSuchRoom)?;
    let seat = answer.await.map_err(|_| ErrorKind::NoSuchRoom)??;
    Ok((room, seat))
}

/// Lets through short bursts, but not a flood.
struct Allowance {
    left: f64,
    at: Instant,
}

impl Allowance {
    const PER_SEC: f64 = 15.0;
    const BURST: f64 = 60.0;

    fn new() -> Self {
        Self { left: Self::BURST, at: Instant::now() }
    }

    fn spend(&mut self) -> bool {
        let now = Instant::now();
        self.left = (self.left + (now - self.at).as_secs_f64() * Self::PER_SEC).min(Self::BURST) - 1.0;
        self.at = now;
        self.left >= 0.0
    }
}
