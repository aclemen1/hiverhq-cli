//! `hiver mcp` — MCP (Model Context Protocol) server over stdio.
//!
//! Hand-rolled JSON-RPC 2.0, line-delimited on stdin/stdout (same pattern
//! as rstudio-cli / macos-cli — no external MCP SDK). The tool catalog is
//! derived from the ActionSpec registry (single source of truth):
//!
//! - `tools/list` returns the full catalog; a small bootstrap core is
//!   marked `_meta["anthropic/alwaysLoad"] = true` so Claude Code keeps
//!   those schemas in context while deferring the rest.
//! - `tools_search` mirrors the `hiver schema` drill-down.
//! - `tools/call` re-invokes this very binary as a subprocess
//!   (`hiver --format json <path> ...`), so MCP reuses 100% of the CLI
//!   dispatch, config resolution, rate limiting and error mapping.
//!
//! Credential and filesystem management (auth / config / skill) is
//! deliberately NOT exposed as MCP tools.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::VERSION;
use crate::commands::skill;
use crate::error::CliError;
use crate::schema::{ActionSpec, BrowseResult, ParamKind, ParamSpec, browse, registry};

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Tools whose schemas Claude Code should keep loaded from the start.
const BOOTSTRAP_CORE: &[&str] = &[
    "meta_version",
    "meta_status",
    "tools_search",
    "inboxes_list",
    "conversations_list",
];

/// Categories not exposed over MCP: credential/filesystem management (auth,
/// config, skill) and the generic internal escape hatch (ext) — the latter
/// is an unconstrained internal-call surface, too broad for an agent tool.
/// `notes` IS exposed (it needs the bridge running; it errors clearly if not).
const EXCLUDED_CATEGORIES: &[&str] = &["auth", "config", "skill", "ext"];

pub fn run() -> Result<i32, CliError> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| CliError::internal(format!("stdin read: {e}")))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                write_message(
                    &mut stdout,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": { "code": -32700, "message": "parse error" },
                    }),
                );
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        // Notifications (no id) need no response.
        let Some(id) = id else { continue };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let response = match handle(method, &params) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(RpcError { code, message }) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": code, "message": message },
            }),
        };
        write_message(&mut stdout, &response);
    }
    Ok(0)
}

fn write_message(stdout: &mut std::io::Stdout, msg: &Value) {
    let raw = serde_json::to_string(msg).expect("JSON-RPC messages are always serializable");
    let _ = writeln!(stdout, "{raw}");
    let _ = stdout.flush();
}

struct RpcError {
    code: i64,
    message: String,
}

impl RpcError {
    fn method_not_found(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("method not found: {method}"),
        }
    }
    fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
        }
    }
}

fn handle(method: &str, params: &Value) -> Result<Value, RpcError> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "hiver-cli", "version": VERSION },
            "instructions": skill::mcp_instructions(),
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools_list() })),
        "tools/call" => tools_call(params),
        _ => Err(RpcError::method_not_found(method)),
    }
}

/// MCP tool name for an action: `<category>_<action>`, hyphens → underscores.
pub fn mcp_name(action: &ActionSpec) -> String {
    format!(
        "{}_{}",
        action.category.replace('-', "_"),
        action.name.replace('-', "_")
    )
}

/// Actions exposed over MCP.
fn exposed_actions() -> Vec<&'static ActionSpec> {
    registry()
        .into_iter()
        .filter(|a| !EXCLUDED_CATEGORIES.contains(&a.category))
        .collect()
}

fn find_action(tool_name: &str) -> Option<&'static ActionSpec> {
    exposed_actions()
        .into_iter()
        .find(|a| mcp_name(a) == tool_name)
}

fn tools_list() -> Vec<Value> {
    let mut tools: Vec<Value> = vec![tools_search_descriptor()];
    for action in exposed_actions() {
        tools.push(tool_to_json(action));
    }
    tools
}

fn tool_to_json(action: &ActionSpec) -> Value {
    let name = mcp_name(action);
    let mut tool = json!({
        "name": name,
        "description": action.summary,
        "inputSchema": build_input_schema(action),
    });
    if BOOTSTRAP_CORE.contains(&name.as_str()) {
        tool["_meta"] = json!({ "anthropic/alwaysLoad": true });
    }
    tool
}

fn tools_search_descriptor() -> Value {
    json!({
        "name": "tools_search",
        "description": "Drill into the hiver tool catalog. No args → categories; \
                        {category} → its actions; {category, action} → full spec with \
                        input_schema and mcp_tool_name; {search} → regex search. \
                        Shortcut: tool names follow <category>_<action> with hyphens \
                        as underscores, so you can often call directly.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "category": { "type": "string", "description": "Category to drill into." },
                "action": { "type": "string", "description": "Action to fully describe (requires category)." },
                "search": { "type": "string", "description": "Case-insensitive regex over category/name/summary. Mutually exclusive with category/action." },
            },
        },
        "_meta": { "anthropic/alwaysLoad": true },
    })
}

/// JSON-Schema property name for a ParamSpec (`--sort-by` → `sort_by`).
fn prop_name(param: &ParamSpec) -> String {
    param.name.trim_start_matches("--").replace('-', "_")
}

fn is_positional(param: &ParamSpec) -> bool {
    !param.name.starts_with("--")
}

fn build_input_schema(action: &ActionSpec) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required: Vec<String> = Vec::new();
    for param in action.params {
        let name = prop_name(param);
        let mut prop = match param.kind {
            ParamKind::String | ParamKind::Json => json!({ "type": "string" }),
            ParamKind::Integer => json!({ "type": "integer" }),
            ParamKind::Bool => json!({ "type": "boolean" }),
            ParamKind::Enum => json!({ "type": "string", "enum": param.allowed }),
        };
        let mut description = param.description.to_string();
        if matches!(param.kind, ParamKind::Json) {
            description.push_str(" (JSON passed as a string)");
        }
        prop["description"] = json!(description);
        if let Some(default) = param.default {
            prop["default"] = json!(default);
        }
        if param.required {
            required.push(name.clone());
        }
        properties.insert(name, prop);
    }
    if action.inbox_scoped {
        properties.insert(
            "inbox".into(),
            json!({
                "type": "string",
                "description": "Inbox id. Optional when HIVER_INBOX_ID or the configured default_inbox resolves.",
            }),
        );
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
}

/// CLI subcommand path for an action (mostly `[category, action]`, with
/// the top-level carve-outs).
fn cli_path(action: &ActionSpec) -> Vec<&'static str> {
    match (action.category, action.name) {
        ("meta", "version") => vec!["version"],
        ("meta", "status") => vec!["status"],
        ("raw", "call") => vec!["raw"],
        (cat, name) => vec![cat, name],
    }
}

fn tools_call(params: &Value) -> Result<Value, RpcError> {
    let tool_name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("missing tool name"))?;
    let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
    let arguments = arguments
        .as_object()
        .cloned()
        .ok_or_else(|| RpcError::invalid_params("arguments must be an object"))?;

    if tool_name == "tools_search" {
        return Ok(run_tools_search(&arguments));
    }

    let Some(action) = find_action(tool_name) else {
        return Ok(error_result(&format!(
            "unknown tool '{tool_name}'. Use tools_search to browse the catalog."
        )));
    };

    let argv = match build_argv(action, &arguments) {
        Ok(argv) => argv,
        Err(message) => return Ok(error_result(&message)),
    };
    Ok(invoke_self(&argv))
}

/// In-process tools_search over the shared schema::browse.
fn run_tools_search(args: &serde_json::Map<String, Value>) -> Value {
    let category = args.get("category").and_then(Value::as_str);
    let action = args.get("action").and_then(Value::as_str);
    let search = args.get("search").and_then(Value::as_str);
    let matcher_re = match search {
        Some(pattern) => match regex_lite::RegexBuilder::new(pattern)
            .case_insensitive(true)
            .build()
        {
            Ok(re) => Some(re),
            Err(e) => return error_result(&format!("invalid search regex: {e}")),
        },
        None => None,
    };
    let matcher = matcher_re.as_ref().map(|re| move |s: &str| re.is_match(s));
    match browse(
        category,
        action,
        matcher.as_ref().map(|m| m as &dyn Fn(&str) -> bool),
    ) {
        Ok(BrowseResult::Action(spec, mut value)) => {
            // Leaf level: augment with the ready-to-call MCP surface.
            value["mcp_tool_name"] = json!(mcp_name(spec));
            value["input_schema"] = build_input_schema(spec);
            success_result(&value)
        }
        Ok(other) => success_result(&other.into_value()),
        Err(e) => error_result(&e.to_string()),
    }
}

/// Translate MCP arguments to a CLI argv, validating against the
/// ActionSpec (unknown keys are rejected before spawning anything).
fn build_argv(
    action: &ActionSpec,
    args: &serde_json::Map<String, Value>,
) -> Result<Vec<String>, String> {
    let mut known: Vec<String> = action.params.iter().map(prop_name).collect();
    if action.inbox_scoped {
        known.push("inbox".into());
    }
    for key in args.keys() {
        if !known.contains(key) {
            return Err(format!(
                "unknown argument '{key}' for tool {} (known: {})",
                mcp_name(action),
                known.join(", ")
            ));
        }
    }

    let mut argv: Vec<String> = vec!["--format".into(), "json".into()];
    if let Some(inbox) = args.get("inbox") {
        let Some(v) = scalar_to_string(inbox) else {
            return Err("inbox must be a string".into());
        };
        argv.push("--inbox".into());
        argv.push(v);
    }
    argv.extend(cli_path(action).into_iter().map(String::from));

    // Positionals first, in declaration order.
    for param in action.params.iter().filter(|p| is_positional(p)) {
        let name = prop_name(param);
        match args.get(&name) {
            Some(Value::Array(items)) => {
                for item in items {
                    argv.push(
                        scalar_to_string(item)
                            .ok_or_else(|| format!("{name} array items must be scalars"))?,
                    );
                }
            }
            Some(value) => {
                let v = scalar_to_string(value)
                    .ok_or_else(|| format!("{name} must be a scalar (or array)"))?;
                // Multi-value positionals (e.g. tags) also accept a
                // comma-separated string.
                if name == "tags" {
                    argv.extend(v.split(',').map(|s| s.trim().to_string()));
                } else {
                    argv.push(v);
                }
            }
            None if param.required => return Err(format!("missing required argument '{name}'")),
            None => {}
        }
    }

    // Then flags.
    for param in action.params.iter().filter(|p| !is_positional(p)) {
        let name = prop_name(param);
        let Some(value) = args.get(&name) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let flag = format!("--{}", name.replace('_', "-"));
        match param.kind {
            ParamKind::Bool => {
                if value.as_bool() == Some(true) {
                    argv.push(flag);
                }
            }
            _ => {
                let v =
                    scalar_to_string(value).ok_or_else(|| format!("{name} must be a scalar"))?;
                argv.push(flag);
                argv.push(v);
            }
        }
    }
    Ok(argv)
}

fn scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Spawn this very binary with the given argv and translate its JSON
/// envelope into an MCP tool result.
fn invoke_self(argv: &[String]) -> Value {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return error_result(&format!("cannot resolve own binary: {e}")),
    };
    let output = std::process::Command::new(exe)
        .args(argv)
        .stdin(std::process::Stdio::null())
        .output();
    let output = match output {
        Ok(o) => o,
        Err(e) => return error_result(&format!("cannot spawn subprocess: {e}")),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let envelope: Option<Value> = stdout
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str(l.trim()).ok());
    match envelope {
        Some(env) if env.get("ok") == Some(&Value::Bool(true)) => {
            let result = env.get("result").cloned().unwrap_or(Value::Null);
            success_result(&result)
        }
        Some(env) => {
            let error = env.get("error").cloned().unwrap_or(json!({
                "kind": "internal", "message": "malformed envelope"
            }));
            error_result(&serde_json::to_string(&error).unwrap_or_default())
        }
        None => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            error_result(&format!(
                "subprocess produced no JSON envelope (exit: {:?}). stderr: {}",
                output.status.code(),
                stderr.trim()
            ))
        }
    }
}

fn success_result(value: &Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": serde_json::to_string(value).unwrap_or_default() }],
        "isError": false,
    })
}

fn error_result(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::find;

    #[test]
    fn bootstrap_core_tools_exist() {
        let names: Vec<String> = tools_list()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        for core in BOOTSTRAP_CORE {
            assert!(
                names.contains(&core.to_string()),
                "missing core tool {core}"
            );
        }
    }

    #[test]
    fn excluded_categories_are_not_exposed() {
        for tool in tools_list() {
            let name = tool["name"].as_str().unwrap();
            for cat in EXCLUDED_CATEGORIES {
                assert!(
                    !name.starts_with(&format!("{cat}_")),
                    "excluded tool exposed: {name}"
                );
            }
        }
    }

    #[test]
    fn core_tools_carry_always_load() {
        for tool in tools_list() {
            let name = tool["name"].as_str().unwrap();
            let has_meta = tool
                .get("_meta")
                .and_then(|m| m.get("anthropic/alwaysLoad"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            assert_eq!(
                has_meta,
                BOOTSTRAP_CORE.contains(&name),
                "alwaysLoad mismatch on {name}"
            );
        }
    }

    #[test]
    fn build_argv_update_full() {
        let action = find("conversations", "update").unwrap();
        let args = serde_json::from_str::<Value>(
            r#"{"conversation_id": "42", "status": "closed", "apply_tags": "a,b", "inbox": "343"}"#,
        )
        .unwrap();
        let argv = build_argv(action, args.as_object().unwrap()).unwrap();
        assert_eq!(
            argv,
            vec![
                "--format",
                "json",
                "--inbox",
                "343",
                "conversations",
                "update",
                "42",
                "--status",
                "closed",
                "--apply-tags",
                "a,b",
            ]
        );
    }

    #[test]
    fn build_argv_tags_accepts_array() {
        let action = find("conversations", "tag").unwrap();
        let args = serde_json::from_str::<Value>(
            r#"{"conversation_id": "42", "tags": ["Urgent", "Billing"]}"#,
        )
        .unwrap();
        let argv = build_argv(action, args.as_object().unwrap()).unwrap();
        assert_eq!(
            argv,
            vec![
                "--format",
                "json",
                "conversations",
                "tag",
                "42",
                "Urgent",
                "Billing"
            ]
        );
    }

    #[test]
    fn build_argv_rejects_unknown_keys() {
        let action = find("conversations", "get").unwrap();
        let args =
            serde_json::from_str::<Value>(r#"{"conversation_id": "42", "nope": 1}"#).unwrap();
        assert!(build_argv(action, args.as_object().unwrap()).is_err());
    }

    #[test]
    fn build_argv_requires_required_positionals() {
        let action = find("conversations", "get").unwrap();
        let args = serde_json::from_str::<Value>(r#"{}"#).unwrap();
        assert!(build_argv(action, args.as_object().unwrap()).is_err());
    }

    #[test]
    fn meta_actions_map_to_top_level_cli_paths() {
        assert_eq!(cli_path(find("meta", "version").unwrap()), vec!["version"]);
        assert_eq!(cli_path(find("meta", "status").unwrap()), vec!["status"]);
        assert_eq!(cli_path(find("raw", "call").unwrap()), vec!["raw"]);
    }
}
