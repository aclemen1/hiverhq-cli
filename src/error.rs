use serde::Serialize;
use serde_json::Value;
use std::fmt;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Bad CLI usage: missing/invalid arguments, unresolved inbox, etc.
    /// The agent can fix and retry.
    UserError,
    /// Missing or rejected API key (401/403 upstream, or no key configured).
    AuthError,
    /// The Hiver API rejected the request (4xx/5xx other than auth/429).
    /// The upstream message is included when the API provides one.
    ApiError,
    /// 429 persisted through the bounded backoff. Do NOT retry in a loop:
    /// Hiver blacklists keys that hammer after 429s.
    RateLimited,
    /// Transport-level failure (DNS, TLS, connection refused/reset).
    NetworkError,
    /// The HTTP request exceeded --timeout.
    Timeout,
    /// CLI bug. Please report.
    Internal,
}

#[derive(Debug)]
pub struct CliError {
    pub kind: ErrorKind,
    pub code: i32,
    pub message: String,
    /// Optional structured extras merged into the `error` object of the
    /// JSON envelope (alongside `code`/`kind`/`message`) — e.g. the HTTP
    /// status, method and path of a failed API call. Must be a JSON
    /// object when set (its keys are spread into `error`).
    pub details: Option<Value>,
}

impl CliError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: 1,
            message: message.into(),
            details: None,
        }
    }

    /// Attach structured extras (a JSON object) to be merged into the
    /// `error` envelope. Chainable.
    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn user(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::UserError, message)
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::AuthError, message)
    }

    pub fn api(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::ApiError, message)
    }

    pub fn rate_limited(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::RateLimited, message)
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NetworkError, message)
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Timeout, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for CliError {}

impl From<anyhow::Error> for CliError {
    fn from(err: anyhow::Error) -> Self {
        if let Some(e) = err.downcast_ref::<CliError>() {
            return Self {
                kind: e.kind,
                code: e.code,
                message: e.message.clone(),
                details: e.details.clone(),
            };
        }
        Self::internal(format!("{err:#}"))
    }
}
