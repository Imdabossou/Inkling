//! Inkling: a multiplayer draw-and-guess game server.
//!
//! Serves the browser client (embedded in the binary) and one WebSocket
//! endpoint, `/ws`. All game state lives in memory.

mod protocol;
mod registry;
mod room;
mod words;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tokio::sync::{mpsc, oneshot};

use protocol::{ClientMsg, JoinReq, ServerMsg};
use registry::{ConnGuard, ConnLimiter, Entry, Registry};
use room::RoomCmd;

struct Config {
    bind: SocketAddr,
    real_ip_header: Option<String>,
    max_per_ip: usize,
    max_conns: usize,
    max_rooms: usize,
}

impl Config {
    fn from_env() -> Config {
        fn num(key: &str, default: usize) -> usize {
            std::env::var(key)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        }
        let bind = std::env::var("INKLING_BIND")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 8080)));
        let real_ip_header = std::env::var("INKLING_REAL_IP_HEADER")
            .ok()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty());
        Config {
            bind,
            real_ip_header,
            max_per_ip: num("INKLING_MAX_PER_IP", 12),
            max_conns: num("INKLING_MAX_CONNECTIONS", 4000),
            max_rooms: num("INKLING_MAX_ROOMS", 1000),
        }
    }
}

#[derive(Clone)]
struct AppState {
    registry: Arc<Registry>,
    limiter: Arc<ConnLimiter>,
    real_ip_header: Option<Arc<str>>,
}

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "inkling=info".into()),
        )
        .init();
    let cfg = Config::from_env();
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        std::process::exit(healthcheck(cfg.bind));
    }
    let state = AppState {
        registry: Registry::new(cfg.max_rooms),
        limiter: ConnLimiter::new(cfg.max_conns, cfg.max_per_ip),
        real_ip_header: cfg.real_ip_header.as_deref().map(Arc::from),
    };

    let app = Router::new()
        .route("/", get(page))
        .route("/r/{code}", get(page))
        .route(
            "/app.js",
            get(|| async { asset("text/javascript", include_str!("../web/app.js")) }),
        )
        .route(
            "/theme.js",
            get(|| async { asset("text/javascript", include_str!("../web/theme.js")) }),
        )
        .route(
            "/style.css",
            get(|| async { asset("text/css", include_str!("../web/style.css")) }),
        )
        .route(
            "/icon.svg",
            get(|| async { asset("image/svg+xml", include_str!("../web/icon.svg")) }),
        )
        .route(
            "/manifest.webmanifest",
            get(|| async {
                asset(
                    "application/manifest+json",
                    include_str!("../web/manifest.webmanifest"),
                )
            }),
        )
        .route("/healthz", get(health))
        .route("/ws", get(ws_upgrade))
        .layer(middleware::from_fn(security_headers))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .expect("bind address");
    tracing::info!("Inkling listening on http://{}", cfg.bind);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await
    .expect("server");
}

/// Exit code 0 if the server on `bind` answers /healthz (for container health checks).
fn healthcheck(mut bind: SocketAddr) -> i32 {
    use std::io::{Read, Write};
    if bind.ip().is_unspecified() {
        bind.set_ip(IpAddr::from([127, 0, 0, 1]));
    }
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&bind, Duration::from_secs(3)) else {
        return 1;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    if s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .is_err()
    {
        return 1;
    }
    let mut buf = [0u8; 64];
    match s.read(&mut buf) {
        Ok(n) if buf[..n].starts_with(b"HTTP/1.0 200") || buf[..n].starts_with(b"HTTP/1.1 200") => {
            0
        }
        _ => 1,
    }
}

async fn shutdown() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal");
        tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}

async fn page() -> Response {
    asset(
        "text/html; charset=utf-8",
        include_str!("../web/index.html"),
    )
}

fn asset(kind: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

async fn health(State(st): State<AppState>) -> impl IntoResponse {
    format!("ok rooms={}\n", st.registry.room_count())
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data: blob:; style-src 'self'; script-src 'self'; \
             connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    res
}

fn client_ip(st: &AppState, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    st.real_ip_header
        .as_deref()
        .and_then(|name| headers.get(name))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(peer.ip())
}

async fn ws_upgrade(
    ws: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(st): State<AppState>,
) -> Response {
    let ip = client_ip(&st, &headers, peer);
    let Some(guard) = st.limiter.acquire(ip) else {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many connections").into_response();
    };
    ws.max_message_size(32 * 1024)
        .max_frame_size(32 * 1024)
        .on_upgrade(move |socket| connection(socket, st, guard))
}

async fn send_error(socket: &mut WebSocket, msg: &str) {
    let _ = socket
        .send(Message::Text(ServerMsg::Error { msg }.json().into()))
        .await;
    let _ = socket.send(Message::Close(None)).await;
}

/// Find or make the room a join request asks for.
fn resolve(st: &AppState, req: &JoinReq) -> Result<Entry, &'static str> {
    match req.mode.as_str() {
        "public" => st
            .registry
            .find_public()
            .ok_or("The server is full right now. Try again soon."),
        "create" => st
            .registry
            .create(false)
            .map(|(_, e)| e)
            .ok_or("The server is full right now. Try again soon."),
        "code" => st
            .registry
            .get(&req.code)
            .ok_or("That room doesn't exist (or has closed)."),
        _ => Err("Unknown join mode."),
    }
}

/// Simple token bucket so one socket can't flood its room.
struct Bucket {
    tokens: f64,
    last: Instant,
}

impl Bucket {
    const CAPACITY: f64 = 80.0;
    const PER_SEC: f64 = 50.0;

    fn take(&mut self) -> bool {
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.last).as_secs_f64() * Self::PER_SEC)
            .min(Self::CAPACITY);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

async fn connection(mut socket: WebSocket, st: AppState, _guard: ConnGuard) {
    // The first message must be a join, and soon.
    let first = match tokio::time::timeout(Duration::from_secs(10), socket.recv()).await {
        Ok(Some(Ok(Message::Text(t)))) => t,
        _ => return,
    };
    let mut req = match serde_json::from_str::<ClientMsg>(&first) {
        Ok(ClientMsg::Join(req)) => req,
        _ => return send_error(&mut socket, "Expected a join message.").await,
    };

    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let (out_tx, mut out_rx) = mpsc::channel(512);
    let mut entry = None;
    // A room may close between lookup and join; retry a few times.
    for _ in 0..3 {
        let candidate = match resolve(&st, &req) {
            Ok(e) => e,
            Err(msg) => return send_error(&mut socket, msg).await,
        };
        let (reply_tx, reply_rx) = oneshot::channel();
        let cmd = RoomCmd::Join {
            conn,
            req: req.clone(),
            out: out_tx.clone(),
            reply: reply_tx,
        };
        if candidate.tx.send(cmd).await.is_ok() {
            match reply_rx.await {
                Ok(Ok(())) => {
                    entry = Some(candidate);
                    break;
                }
                Ok(Err(msg)) => return send_error(&mut socket, &msg).await,
                Err(_) => {}
            }
        }
        // A reconnect token is only good in the room that issued it.
        req.token.clear();
    }
    drop(out_tx);
    let Some(entry) = entry else {
        return send_error(&mut socket, "Couldn't join that room. Please try again.").await;
    };

    let mut bucket = Bucket {
        tokens: Bucket::CAPACITY,
        last: Instant::now(),
    };
    let mut dropped = 0u32;
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let text = match incoming {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => continue,
                };
                if !bucket.take() {
                    dropped += 1;
                    if dropped > 400 {
                        break;
                    }
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<ClientMsg>(&text) else { continue };
                if entry.tx.send(RoomCmd::Msg { conn, msg }).await.is_err() {
                    break;
                }
            }
            out = out_rx.recv() => match out {
                Some(text) => {
                    if socket.send(Message::Text(text)).await.is_err() {
                        break;
                    }
                }
                // The room let go of us (kicked, replaced or closed).
                None => {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            },
        }
    }
    let _ = entry.tx.send(RoomCmd::Leave { conn }).await;
}
