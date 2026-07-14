//! `hiver ext call <METHOD> <PATH>` — generic internal call through the
//! bridge (EXPERIMENTAL). The internal analogue of `raw`: it relays an
//! arbitrary call to Hiver's in-browser `grexit.HiverAxios` via the local
//! `hiver bridge` daemon + companion extension.
//!
//! This is a broad, unconstrained internal surface, so it is CLI-only and
//! deliberately NOT exposed as an MCP tool.

use clap::Subcommand;
use serde_json::Value;

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[ActionSpec {
    category: "ext",
    name: "call",
    summary: "Relay an arbitrary internal call through the bridge (escape hatch). EXPERIMENTAL.",
    description: "Sends {method, path, params} to Hiver's in-browser grexit.HiverAxios via the \
                  local `hiver bridge` + extension. Path is relative to Hiver's internal base \
                  (e.g. /refresh-thread-notes, /follow, /notes/addNote). Requires the bridge \
                  running, the extension loaded, and a Hiver Gmail tab open. CLI-only (not an \
                  MCP tool). Undocumented/unsupported.",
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
            description: "Internal path, e.g. /refresh-thread-notes.",
        },
        ParamSpec {
            name: "--params",
            kind: ParamKind::Json,
            required: false,
            default: None,
            allowed: &[],
            description: "JSON object of params (sent as query by HiverAxios).",
        },
    ],
    examples: &[ExampleSpec {
        cmd: "hiver ext call POST /refresh-thread-notes --params '{\"x_gm_thrid\":\"19f…\",\"email\":\"\"}'",
        explanation: "Raw internal notes fetch via the bridge.",
    }],
    returns: "Whatever the internal endpoint returns (the `data` payload)",
    errors: &[ErrorSpec {
        kind: "user_error",
        when: "--params is not valid JSON.",
    }],
    http: Some(("*", "grexit.HiverAxios")),
    inbox_scoped: false,
}];

#[derive(Subcommand, Debug)]
pub enum ExtCmd {
    /// Relay an arbitrary internal call through the bridge (escape hatch).
    Call {
        /// HTTP method.
        #[arg(value_parser = ["GET", "POST", "PATCH", "PUT", "DELETE"])]
        method: String,
        /// Internal path, e.g. /refresh-thread-notes.
        path: String,
        /// JSON object of params.
        #[arg(long)]
        params: Option<String>,
    },
}

pub fn run(cmd: &ExtCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    match cmd {
        ExtCmd::Call {
            method,
            path,
            params,
        } => {
            let params: Value = match params {
                Some(raw) => serde_json::from_str(raw)
                    .map_err(|e| CliError::user(format!("--params is not valid JSON: {e}")))?,
                None => Value::Object(Default::default()),
            };
            let data = crate::commands::bridge::call(
                &ctx.cfg.bridge_url,
                method,
                path,
                params,
                ctx.cfg.user_email.as_deref(),
                ctx.cfg.timeout,
            )?;
            Ok(Reply::Wrapped(Some(data)))
        }
    }
}
