//! HTTP client for the Hiver REST API.
//!
//! Hard upstream constraints this module owns so no caller has to think
//! about them:
//!   - 1 request/second per account: an in-process throttle spaces
//!     consecutive requests (matters for `--all` pagination loops).
//!   - 429 responses: bounded exponential backoff (Retry-After honoured
//!     when present). Never unbounded — Hiver blacklists keys that keep
//!     hammering after 429s.
//!   - Responses arrive wrapped in `{"data": ...}`; errors in either
//!     `{"errors":[{"message":...}]}` or `{"Message":"..."}`.

use std::cell::Cell;
use std::io::Read;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::ResolvedConfig;
use crate::error::CliError;

/// Minimum spacing between two requests from this process (Hiver: 1 RPS).
/// Overridable via HIVER_MIN_INTERVAL_MS so tests don't sleep for real.
fn min_request_interval() -> Duration {
    std::env::var("HIVER_MIN_INTERVAL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(1))
}

/// Maximum number of retries after a 429 (so up to N+1 attempts total).
const MAX_RATE_LIMIT_RETRIES: u32 = 3;

pub struct HiverClient {
    agent: ureq::Agent,
    api_key: String,
    base_url: String,
    retry_enabled: bool,
    /// Base backoff delay. Overridable via HIVER_RETRY_BASE_MS so the
    /// integration tests don't spend seconds sleeping.
    retry_base: Duration,
    last_request: Cell<Option<Instant>>,
}

impl HiverClient {
    pub fn new(cfg: &ResolvedConfig, retry_enabled: bool) -> Result<Self, CliError> {
        let api_key = cfg.require_key()?.to_string();
        let agent_cfg = ureq::Agent::config_builder()
            .timeout_global(Some(cfg.timeout))
            // We map non-2xx statuses to CliError ourselves (the error
            // body carries the upstream message).
            .http_status_as_error(false)
            .build();
        let retry_base = std::env::var("HIVER_RETRY_BASE_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .map(Duration::from_millis)
            .unwrap_or(Duration::from_secs(1));
        Ok(Self {
            agent: agent_cfg.into(),
            api_key,
            base_url: cfg.base_url.trim_end_matches('/').to_string(),
            retry_enabled,
            retry_base,
            last_request: Cell::new(None),
        })
    }

    pub fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value, CliError> {
        self.request("GET", path, query, None)
    }

    pub fn post_json(&self, path: &str, body: &Value) -> Result<Value, CliError> {
        self.request("POST", path, &[], Some(body))
    }

    pub fn patch_json(&self, path: &str, body: &Value) -> Result<Value, CliError> {
        self.request("PATCH", path, &[], Some(body))
    }

    pub fn call(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Value, CliError> {
        self.request(method, path, query, body)
    }

    /// The one true request path: throttle, auth header, bounded 429
    /// backoff, error mapping, `{"data": ...}` unwrapping.
    fn request(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Value, CliError> {
        let url = self.build_url(path, query)?;
        let mut attempt: u32 = 0;
        loop {
            self.throttle();
            let (status, headers_retry_after, raw) = self.send(method, &url, body)?;
            if status == 429 {
                if !self.retry_enabled || attempt >= MAX_RATE_LIMIT_RETRIES {
                    return Err(CliError::rate_limited(format!(
                        "Hiver rate limit hit (1 req/s, 5000/day) and still 429 after \
                         {} attempt(s). Do not retry in a loop; wait before trying again.",
                        attempt + 1
                    ))
                    .with_details(json!({
                        "status": 429,
                        "attempts": attempt + 1,
                        "method": method,
                        "path": path,
                    })));
                }
                let delay =
                    headers_retry_after.unwrap_or_else(|| self.retry_base * 2u32.pow(attempt));
                std::thread::sleep(delay);
                attempt += 1;
                continue;
            }
            return finish(method, path, status, raw);
        }
    }

    fn build_url(&self, path: &str, query: &[(&str, String)]) -> Result<String, CliError> {
        let mut url = format!("{}/{}", self.base_url, path.trim_start_matches('/'));
        if !query.is_empty() {
            let qs: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{k}={}", urlencode(v)))
                .collect();
            url.push('?');
            url.push_str(&qs.join("&"));
        }
        Ok(url)
    }

    /// Space consecutive requests at least the minimum interval apart.
    fn throttle(&self) {
        if let Some(prev) = self.last_request.get() {
            let interval = min_request_interval();
            let elapsed = prev.elapsed();
            if elapsed < interval {
                std::thread::sleep(interval - elapsed);
            }
        }
        self.last_request.set(Some(Instant::now()));
    }

    /// One HTTP round-trip. Returns (status, parsed Retry-After, body text).
    fn send(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Option<Duration>, String), CliError> {
        let mut builder = ureq::http::Request::builder()
            .method(method)
            .uri(url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Accept", "application/json")
            .header("User-Agent", format!("hiver-cli/{}", crate::VERSION));
        if body.is_some() {
            builder = builder.header("Content-Type", "application/json");
        }
        let payload = body.map(|b| b.to_string()).unwrap_or_default();
        let request = builder
            .body(payload)
            .map_err(|e| CliError::internal(format!("cannot build request: {e}")))?;
        let mut response = self.agent.run(request).map_err(map_transport_error)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("Retry-After")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .map(Duration::from_secs);
        let mut raw = String::new();
        response
            .body_mut()
            .as_reader()
            .read_to_string(&mut raw)
            .map_err(|e| CliError::network(format!("cannot read response body: {e}")))?;
        Ok((status, retry_after, raw))
    }
}

/// Map final (non-429) responses to the envelope result or a typed error.
fn finish(method: &str, path: &str, status: u16, raw: String) -> Result<Value, CliError> {
    if (200..300).contains(&status) {
        if raw.trim().is_empty() {
            return Ok(Value::Null);
        }
        let parsed: Value = serde_json::from_str(&raw).map_err(|e| {
            CliError::api(format!("Hiver returned non-JSON body: {e}"))
                .with_details(json!({"status": status, "method": method, "path": path}))
        })?;
        // Unwrap the documented {"data": ...} envelope; tolerate bodies
        // without it (raw escape hatch, future endpoints).
        return Ok(match parsed {
            Value::Object(mut map) if map.contains_key("data") => {
                map.remove("data").unwrap_or(Value::Null)
            }
            other => other,
        });
    }
    let message =
        parse_error_message(&raw).unwrap_or_else(|| format!("Hiver API returned HTTP {status}"));
    let details = json!({"status": status, "method": method, "path": path});
    let err = match status {
        401 | 403 => CliError::auth(format!(
            "{message} — check HIVER_API_KEY / `hiver auth set` (HTTP {status})"
        )),
        _ => CliError::api(message),
    };
    Err(err.with_details(details))
}

/// The API documents two error shapes:
///   {"errors": [{"message": "..."}]}  and  {"Message": "..."}
pub fn parse_error_message(raw: &str) -> Option<String> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if let Some(arr) = v.get("errors").and_then(Value::as_array) {
        let msgs: Vec<&str> = arr
            .iter()
            .filter_map(|e| e.get("message").and_then(Value::as_str))
            .collect();
        if !msgs.is_empty() {
            return Some(msgs.join("; "));
        }
    }
    if let Some(m) = v.get("Message").and_then(Value::as_str) {
        return Some(m.to_string());
    }
    if let Some(m) = v.get("message").and_then(Value::as_str) {
        return Some(m.to_string());
    }
    None
}

fn map_transport_error(err: ureq::Error) -> CliError {
    match err {
        ureq::Error::Timeout(_) => CliError::timeout(format!("request timed out: {err}")),
        other => CliError::network(format!("network error: {other}")),
    }
}

/// Percent-encode a query-string value (RFC 3986 unreserved kept as-is).
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_errors_array_shape() {
        let raw = r#"{"errors":[{"message":"bad inbox"},{"message":"no access"}]}"#;
        assert_eq!(
            parse_error_message(raw).as_deref(),
            Some("bad inbox; no access")
        );
    }

    #[test]
    fn parses_capital_message_shape() {
        assert_eq!(
            parse_error_message(r#"{"Message":"Not found"}"#).as_deref(),
            Some("Not found")
        );
    }

    #[test]
    fn parses_lowercase_message_shape() {
        assert_eq!(
            parse_error_message(r#"{"message":"nope"}"#).as_deref(),
            Some("nope")
        );
    }

    #[test]
    fn non_json_error_body_yields_none() {
        assert_eq!(parse_error_message("<html>502</html>"), None);
    }

    #[test]
    fn urlencode_escapes_reserved() {
        assert_eq!(urlencode("a b@c.io"), "a%20b%40c.io");
        assert_eq!(urlencode("safe-._~"), "safe-._~");
    }

    #[test]
    fn finish_unwraps_data() {
        let out = finish("GET", "/inboxes", 200, r#"{"data":{"id":"1"}}"#.into()).unwrap();
        assert_eq!(out, serde_json::json!({"id": "1"}));
    }

    #[test]
    fn finish_maps_401_to_auth_error() {
        let err = finish("GET", "/inboxes", 401, r#"{"Message":"bad key"}"#.into()).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::AuthError);
        assert!(err.message.contains("bad key"));
    }

    #[test]
    fn finish_maps_404_to_api_error() {
        let err = finish("GET", "/inboxes/9", 404, r#"{"Message":"nope"}"#.into()).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::ApiError);
    }

    #[test]
    fn finish_204_returns_null() {
        assert_eq!(
            finish("PATCH", "/x", 204, String::new()).unwrap(),
            Value::Null
        );
    }
}
