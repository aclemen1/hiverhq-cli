//! `hiver raw` — escape hatch for endpoints not yet wrapped.

use clap::Args;
use serde_json::Value;

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[ActionSpec {
    category: "raw",
    name: "call",
    summary: "Call any Hiver API method+path (escape hatch).",
    description: "Path is relative to the base URL (https://api2.hiverhq.com/v1). \
                  The response goes through the same {\"data\": ...} unwrapping, \
                  rate-limit backoff and error mapping as wrapped commands. Invoked \
                  as `hiver raw <METHOD> <PATH>` (no `call` token on the CLI).",
    params: &[
        ParamSpec {
            name: "method",
            kind: ParamKind::Enum,
            required: true,
            default: None,
            allowed: &["GET", "POST", "PATCH", "PUT", "DELETE"],
            description: "HTTP method.",
        },
        ParamSpec {
            name: "path",
            kind: ParamKind::String,
            required: true,
            default: None,
            allowed: &[],
            description: "Path relative to the base URL, e.g. inboxes/343/tags.",
        },
        ParamSpec {
            name: "--query",
            kind: ParamKind::String,
            required: false,
            default: None,
            allowed: &[],
            description: "Query parameter as key=value (repeatable).",
        },
        ParamSpec {
            name: "--body",
            kind: ParamKind::Json,
            required: false,
            default: None,
            allowed: &[],
            description: "JSON request body.",
        },
    ],
    examples: &[
        ExampleSpec {
            cmd: "hiver raw GET inboxes --query limit=10",
            explanation: "Same as `hiver inboxes list --limit 10`.",
        },
        ExampleSpec {
            cmd: "hiver raw PATCH inboxes/343/conversations/1 --body '{\"status\":{\"name\":\"closed\"}}'",
            explanation: "Raw conversation update.",
        },
    ],
    returns: "Whatever the API returns (data-unwrapped)",
    errors: &[ErrorSpec {
        kind: "user_error",
        when: "--body is not valid JSON or --query is not key=value.",
    }],
    http: None,
    inbox_scoped: false,
}];

#[derive(Args, Debug)]
pub struct RawCmd {
    /// HTTP method.
    #[arg(value_parser = ["GET", "POST", "PATCH", "PUT", "DELETE"])]
    pub method: String,

    /// Path relative to the base URL, e.g. inboxes/343/tags.
    pub path: String,

    /// Query parameter as key=value (repeatable).
    #[arg(long)]
    pub query: Vec<String>,

    /// JSON request body.
    #[arg(long)]
    pub body: Option<String>,
}

pub fn run(cmd: &RawCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    let client = ctx.client()?;
    let mut query: Vec<(&str, String)> = Vec::new();
    for q in &cmd.query {
        let (k, v) = q
            .split_once('=')
            .ok_or_else(|| CliError::user(format!("--query expects key=value, got '{q}'.")))?;
        query.push((k, v.to_string()));
    }
    let body: Option<Value> = match &cmd.body {
        Some(raw) => Some(
            serde_json::from_str(raw)
                .map_err(|e| CliError::user(format!("--body is not valid JSON: {e}")))?,
        ),
        None => None,
    };
    let value = client.call(&cmd.method, &cmd.path, &query, body.as_ref())?;
    Ok(Reply::Wrapped(Some(value)))
}
