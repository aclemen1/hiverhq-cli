//! Bridge daemon routing test: `hiver ext call` → daemon → fake extension.
//!
//! Spins up `hiver bridge` on an ephemeral port, connects a fake extension
//! over WebSocket that echoes a canned result, then runs `hiver ext call`
//! and asserts the result flows back through the daemon. No browser needed.

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::{Message, connect};

fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

struct Daemon(Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_daemon(port: u16) -> Daemon {
    let exe = env!("CARGO_BIN_EXE_hiver");
    let child = Command::new(exe)
        .arg("bridge")
        .arg("--addr")
        .arg(format!("127.0.0.1:{port}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn hiver bridge");
    // Wait until the port accepts connections.
    let url = format!("ws://127.0.0.1:{port}");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = url;
    Daemon(child)
}

#[test]
fn ext_call_routes_through_daemon_to_extension() {
    let port = free_port();
    let _daemon = start_daemon(port);
    let url = format!("ws://127.0.0.1:{port}");

    // Fake extension: connect, say hello, then answer one call.
    let ext_url = url.clone();
    let ext = thread::spawn(move || {
        // Retry connect until the daemon is ready.
        let mut ws = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match connect(&ext_url) {
                Ok((s, _)) => {
                    ws = Some(s);
                    break;
                }
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
        let mut ws = ws.expect("fake extension could not connect");
        ws.send(Message::Text(
            json!({"type":"hello","role":"extension"}).to_string(),
        ))
        .unwrap();
        // Read one call, echo a canned result.
        loop {
            match ws.read() {
                Ok(Message::Text(t)) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    if v.get("type").and_then(Value::as_str) == Some("call") {
                        let id = v.get("id").and_then(Value::as_str).unwrap_or("");
                        let reply = json!({
                            "type":"result","id":id,"ok":true,
                            "data":{"echo": v.get("path"), "got": v.get("params")}
                        });
                        ws.send(Message::Text(reply.to_string())).unwrap();
                        break;
                    }
                }
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }
    });

    // Give the fake extension a moment to register with the daemon.
    thread::sleep(Duration::from_millis(400));

    // Run the CLI client.
    let exe = env!("CARGO_BIN_EXE_hiver");
    let output = Command::new(exe)
        .args(["ext", "call", "POST", "/whoami", "--params", r#"{"a":1}"#])
        .env("HIVER_BRIDGE_URL", &url)
        .env("HIVER_API_KEY", "test")
        .stdin(Stdio::null())
        .output()
        .expect("spawn hiver ext call");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let env: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("not an envelope: {e}\n{stdout}"));

    assert_eq!(env["ok"], true, "envelope: {env}");
    assert_eq!(env["result"]["echo"], "/whoami");
    assert_eq!(env["result"]["got"]["a"], 1);

    ext.join().unwrap();
}

#[test]
fn ext_call_without_extension_errors_clearly() {
    let port = free_port();
    let _daemon = start_daemon(port);
    let url = format!("ws://127.0.0.1:{port}");
    // Give the daemon a beat to be ready.
    thread::sleep(Duration::from_millis(300));

    let exe = env!("CARGO_BIN_EXE_hiver");
    let output = Command::new(exe)
        .args(["ext", "call", "GET", "/whoami"])
        .env("HIVER_BRIDGE_URL", &url)
        .env("HIVER_API_KEY", "test")
        .stdin(Stdio::null())
        .output()
        .expect("spawn hiver ext call");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let env: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(env["ok"], false);
    assert!(
        env["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no extension connected"),
        "envelope: {env}"
    );
}
