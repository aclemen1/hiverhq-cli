//! `hiver bridge` — local WebSocket daemon bridging the CLI to the Hiver
//! browser extension (EXPERIMENTAL).
//!
//! Why: Hiver's internal endpoints (notes, activity, follow, snooze, …) are
//! not in the public API and are authenticated by the browser session
//! (httpOnly cookie + CSRF). A headless CLI can't call them. The companion
//! extension runs inside the authenticated browser and relays generic calls
//! through Hiver's own `grexit.HiverAxios`. This daemon is the meeting point:
//!
//!   CLI  ──ws──▶  daemon  ──ws──▶  extension  ──▶ grexit.HiverAxios ──▶ Hiver
//!         (short-lived)   (long-lived)
//!
//! Transport is plain `ws://127.0.0.1` with a synchronous WebSocket
//! (tungstenite) over std threads — no async runtime. The single extension
//! connection is owned by one thread that polls (read timeout) so it can
//! interleave reads (results) and writes (forwarded calls).

use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::{Message, WebSocket, accept};

use crate::error::CliError;

pub const DEFAULT_BRIDGE_ADDR: &str = "127.0.0.1:8765";

/// Shared daemon state: the extension's outbound queue and the per-call
/// waiters keyed by request id.
#[derive(Clone, Default)]
struct Hub {
    /// Sender into the extension writer's queue (None until the extension connects).
    ext_tx: Arc<Mutex<Option<Sender<String>>>>,
    /// id → channel a waiting client blocks on for its result.
    pending: Arc<Mutex<HashMap<String, Sender<Value>>>>,
}

pub fn run(addr: &str) -> Result<i32, CliError> {
    let listener = TcpListener::bind(addr)
        .map_err(|e| CliError::internal(format!("bridge: cannot bind {addr}: {e}")))?;
    eprintln!("hiver bridge listening on ws://{addr} (Ctrl-C to stop)");
    let hub = Hub::default();
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let hub = hub.clone();
        std::thread::spawn(move || {
            if let Err(e) = serve_conn(stream, hub) {
                // Connection-level errors are expected (clients disconnect); log at debug only.
                let _ = e;
            }
        });
    }
    Ok(0)
}

fn serve_conn(stream: TcpStream, hub: Hub) -> Result<(), Box<dyn std::error::Error>> {
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    let mut ws = accept(stream)?;
    // Peek the first message to learn the peer's role.
    let first = read_text(&mut ws)?;
    let msg: Value = serde_json::from_str(&first).unwrap_or(Value::Null);
    let is_ext = msg.get("type").and_then(Value::as_str) == Some("hello")
        && msg.get("role").and_then(Value::as_str) == Some("extension");
    if is_ext {
        serve_extension(ws, hub)
    } else {
        serve_client(ws, hub, msg)
    }
}

/// The long-lived extension connection. One thread owns the socket and both
/// polls for results and drains the outbound queue of forwarded calls.
fn serve_extension(
    mut ws: WebSocket<TcpStream>,
    hub: Hub,
) -> Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = channel::<String>();
    *hub.ext_tx.lock().unwrap() = Some(tx);
    eprintln!("hiver bridge: extension connected");
    let result: Result<(), Box<dyn std::error::Error>> = (|| {
        loop {
            // 1) Forward any queued calls.
            while let Ok(out) = rx.try_recv() {
                ws.send(Message::Text(out))?;
            }
            // 2) Poll for a result (read timeout makes this non-blocking-ish).
            match ws.read() {
                Ok(Message::Text(txt)) => dispatch_result(&hub, &txt),
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    })();
    // Extension gone: clear the shared sender so clients fail fast.
    *hub.ext_tx.lock().unwrap() = None;
    eprintln!("hiver bridge: extension disconnected");
    result
}

fn dispatch_result(hub: &Hub, txt: &str) {
    let Ok(v) = serde_json::from_str::<Value>(txt) else {
        return;
    };
    if v.get("type").and_then(Value::as_str) != Some("result") {
        return;
    }
    let Some(id) = v.get("id").and_then(Value::as_str) else {
        return;
    };
    if let Some(waiter) = hub.pending.lock().unwrap().remove(id) {
        let _ = waiter.send(v);
    }
}

/// A short-lived client (a `hiver` subprocess). Its first message is the call.
fn serve_client(
    mut ws: WebSocket<TcpStream>,
    hub: Hub,
    first: Value,
) -> Result<(), Box<dyn std::error::Error>> {
    let id = first
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if first.get("type").and_then(Value::as_str) != Some("call") || id.is_empty() {
        ws.send(Message::Text(
            json!({"type":"result","ok":false,"error":"expected a call with an id"}).to_string(),
        ))?;
        return Ok(());
    }

    // No extension connected → fail fast with an actionable message.
    let ext_tx = { hub.ext_tx.lock().unwrap().clone() };
    let Some(ext_tx) = ext_tx else {
        ws.send(Message::Text(
            json!({"type":"result","id":id,"ok":false,
                   "error":"no extension connected to the bridge. Load the hiver-cli extension in Chrome and open a Hiver Gmail tab."})
            .to_string(),
        ))?;
        return Ok(());
    };

    let (tx, rx) = channel::<Value>();
    hub.pending.lock().unwrap().insert(id.clone(), tx);
    // Forward the call to the extension.
    let forwarded = json!({
        "type": "call",
        "id": id,
        "method": first.get("method").cloned().unwrap_or(json!("GET")),
        "path": first.get("path").cloned().unwrap_or(Value::Null),
        "params": first.get("params").cloned().unwrap_or(json!({})),
        "email": first.get("email").cloned().unwrap_or(Value::Null),
    });
    let _ = ext_tx.send(forwarded.to_string());

    // Wait for the correlated result (bounded).
    let reply = match rx.recv_timeout(Duration::from_secs(45)) {
        Ok(v) => v,
        Err(_) => {
            hub.pending.lock().unwrap().remove(&id);
            json!({"type":"result","id":id,"ok":false,"error":"timed out waiting for the extension"})
        }
    };
    ws.send(Message::Text(reply.to_string()))?;
    Ok(())
}

fn read_text(ws: &mut WebSocket<TcpStream>) -> Result<String, Box<dyn std::error::Error>> {
    // Block (ignoring read-timeout wakeups) until the first text frame.
    loop {
        match ws.read() {
            Ok(Message::Text(t)) => return Ok(t),
            Ok(Message::Close(_)) => return Err("closed before hello".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e.into()),
        }
    }
}

// --- Client side: used by `hiver ext call` and `hiver notes` ---------------

/// Perform one internal call through the bridge. Connects to the daemon,
/// sends `{method, path, params, email}`, returns the `data` on success.
/// `email` is the source-user email the extension uses to fetch the session
/// CSRF (via accountRefresh) — non-secret.
pub fn call(
    bridge_url: &str,
    method: &str,
    path: &str,
    params: Value,
    email: Option<&str>,
    timeout: Duration,
) -> Result<Value, CliError> {
    let id = request_id();
    let (mut ws, _resp) = tungstenite::connect(bridge_url).map_err(|e| {
        CliError::network(format!(
            "cannot reach the bridge at {bridge_url}: {e}. Start it with `hiver bridge`."
        ))
    })?;
    // Best-effort read timeout so a dead daemon doesn't hang us forever.
    if let Ok(inner) = ws.get_ref().try_clone_stream() {
        let _ = inner.set_read_timeout(Some(timeout));
    }
    let call = json!({ "type":"call", "id": id, "method": method, "path": path, "params": params, "email": email });
    ws.send(Message::Text(call.to_string()))
        .map_err(|e| CliError::network(format!("bridge send failed: {e}")))?;
    loop {
        match ws.read() {
            Ok(Message::Text(txt)) => {
                let v: Value = serde_json::from_str(&txt)
                    .map_err(|e| CliError::internal(format!("bad bridge reply: {e}")))?;
                if v.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                    continue;
                }
                let _ = ws.close(None);
                if v.get("ok").and_then(Value::as_bool) == Some(true) {
                    return Ok(v.get("data").cloned().unwrap_or(Value::Null));
                }
                let emsg = v
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("bridge call failed")
                    .to_string();
                let status = v.get("status").and_then(Value::as_i64);
                let kind = if status == Some(401) || status == Some(403) {
                    CliError::auth
                } else {
                    CliError::api
                };
                return Err(kind(emsg).with_details(json!({"via":"bridge","status":status})));
            }
            Ok(Message::Close(_)) => {
                return Err(CliError::network("bridge closed the connection"));
            }
            Ok(_) => {}
            Err(e) => return Err(CliError::network(format!("bridge read failed: {e}"))),
        }
    }
}

/// Cheap unique-ish id without pulling a uuid dependency: pid + a counter.
fn request_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}", std::process::id(), n)
}

/// Small extension trait to grab the underlying stream for timeout tuning.
trait TryCloneStream {
    fn try_clone_stream(&self) -> std::io::Result<TcpStream>;
}
impl TryCloneStream for tungstenite::stream::MaybeTlsStream<TcpStream> {
    fn try_clone_stream(&self) -> std::io::Result<TcpStream> {
        match self {
            tungstenite::stream::MaybeTlsStream::Plain(s) => s.try_clone(),
            _ => Err(std::io::Error::other("non-plain stream")),
        }
    }
}
