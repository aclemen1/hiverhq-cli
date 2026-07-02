//! Live read-only probes against the real Hiver API.
//!
//! Skipped unless HIVER_LIVE_TESTS=1 and HIVER_API_KEY are set. These
//! tests NEVER write (no POST/PATCH): they exist to verify auth wiring,
//! response unwrapping and pagination against production.

mod support;

use serde_json::Value;

fn live_env() -> Option<String> {
    if std::env::var("HIVER_LIVE_TESTS").as_deref() != Ok("1") {
        return None;
    }
    std::env::var("HIVER_API_KEY")
        .ok()
        .filter(|k| !k.is_empty())
}

fn run_live(args: &[&str], key: &str) -> Value {
    let exe = env!("CARGO_BIN_EXE_hiver");
    let output = std::process::Command::new(exe)
        .args(args)
        .env("HIVER_API_KEY", key)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("spawn hiver");
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim()).expect("JSON envelope")
}

#[test]
fn live_inboxes_list_is_readable() {
    let Some(key) = live_env() else {
        eprintln!("skipped (set HIVER_LIVE_TESTS=1 and HIVER_API_KEY)");
        return;
    };
    let env = run_live(&["inboxes", "list"], &key);
    assert_eq!(env["ok"], true, "envelope: {env}");
    assert!(env["result"]["results"].is_array());
}

#[test]
fn live_status_ping_probes_the_api() {
    let Some(key) = live_env() else {
        eprintln!("skipped (set HIVER_LIVE_TESTS=1 and HIVER_API_KEY)");
        return;
    };
    let env = run_live(&["status", "--ping", "--format", "json"], &key);
    assert_eq!(env["ok"], true, "envelope: {env}");
    assert_eq!(env["result"]["ping"]["ok"], true);
}
