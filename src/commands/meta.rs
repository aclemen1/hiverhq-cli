//! Meta commands: `version` and `status`.

use serde_json::{Value, json};

use crate::VERSION;
use crate::commands::Ctx;
use crate::config;
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "meta",
        name: "version",
        summary: "Print the CLI version (= embedded skill version).",
        description: "The binary and its embedded skill share one version constant; \
                      this prints it. Text by default (raw semver), JSON via --format json.",
        params: &[],
        examples: &[ExampleSpec {
            cmd: "hiver version",
            explanation: "Print the version.",
        }],
        returns: "{version}",
        errors: &[],
        http: None,
        inbox_scoped: false,
    },
    ActionSpec {
        category: "meta",
        name: "status",
        summary: "Snapshot of the CLI wiring: key source (redacted), default inbox, base URL.",
        description: "Ideal first call in an agent session. Reads local state only; \
                      pass --ping to also probe the API with GET /inboxes?limit=10 \
                      (off by default — it consumes rate-limit quota).",
        params: &[ParamSpec {
            name: "--ping",
            kind: ParamKind::Bool,
            required: false,
            default: Some("false"),
            allowed: &[],
            description: "Also probe the live API (one GET /inboxes request).",
        }],
        examples: &[
            ExampleSpec {
                cmd: "hiver status",
                explanation: "Local wiring snapshot (no API call).",
            },
            ExampleSpec {
                cmd: "hiver status --ping",
                explanation: "Snapshot + live API reachability probe.",
            },
        ],
        returns: "{version, api_key: {configured, source, redacted}, default_inbox, base_url, config_path, ping?}",
        errors: &[ErrorSpec {
            kind: "auth_error",
            when: "--ping is set but no API key is configured or the key is rejected.",
        }],
        http: None,
        inbox_scoped: false,
    },
];

pub fn version_reply() -> Reply {
    Reply::Adaptive {
        value: json!({ "version": VERSION }),
        text: format!("{VERSION}\n"),
        default_text: true,
    }
}

pub fn status(ctx: &Ctx, ping: bool) -> Result<Reply, CliError> {
    let cfg = &ctx.cfg;
    let mut value = json!({
        "version": VERSION,
        "api_key": {
            "configured": cfg.api_key.is_some(),
            "source": cfg.key_source,
            "redacted": cfg.api_key.as_deref().map(config::redact),
        },
        "default_inbox": cfg.default_inbox,
        "default_inbox_source": cfg.inbox_source,
        "base_url": cfg.base_url,
        "config_path": config::config_path().display().to_string(),
    });
    if ping {
        let client = ctx.client()?;
        let probe = client.get("inboxes", &[("limit", "10".to_string())]);
        let ping_value: Value = match probe {
            Ok(data) => {
                let count = data
                    .get("results")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                json!({ "ok": true, "inboxes_visible": count })
            }
            Err(e) => return Err(e),
        };
        value["ping"] = ping_value;
    }
    let text = render_text(&value);
    Ok(Reply::Adaptive {
        value,
        text,
        default_text: false,
    })
}

fn render_text(v: &Value) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "hiver-cli {}\n",
        v["version"].as_str().unwrap_or("?")
    ));
    let key = &v["api_key"];
    if key["configured"].as_bool().unwrap_or(false) {
        out.push_str(&format!(
            "api key: {} (from {})\n",
            key["redacted"].as_str().unwrap_or("****"),
            key["source"].as_str().unwrap_or("?")
        ));
    } else {
        out.push_str("api key: not configured (set HIVER_API_KEY or run `hiver auth set`)\n");
    }
    match v["default_inbox"].as_str() {
        Some(i) => out.push_str(&format!(
            "default inbox: {i} (from {})\n",
            v["default_inbox_source"].as_str().unwrap_or("?")
        )),
        None => out.push_str("default inbox: none\n"),
    }
    out.push_str(&format!(
        "base url: {}\n",
        v["base_url"].as_str().unwrap_or("?")
    ));
    if let Some(ping) = v.get("ping")
        && !ping.is_null()
    {
        out.push_str(&format!(
            "ping: ok ({} inbox(es) visible)\n",
            ping["inboxes_visible"].as_u64().unwrap_or(0)
        ));
    }
    out
}
