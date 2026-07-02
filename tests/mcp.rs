//! MCP server tests: spawn `hiver mcp` and drive JSON-RPC over stdio.

mod support;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use support::{CannedResponse, MockServer};

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl McpClient {
    fn start(envs: &[(&str, &str)]) -> Self {
        let exe = env!("CARGO_BIN_EXE_hiver");
        let mut child = Command::new(exe)
            .arg("mcp")
            .envs(envs.iter().map(|(k, v)| (k.to_string(), v.to_string())))
            .env("HIVER_MIN_INTERVAL_MS", "10")
            .env("HIVER_RETRY_BASE_MS", "10")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn hiver mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(self.stdin, "{}", serde_json::to_string(&msg).unwrap()).unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(line.trim()).expect("JSON-RPC response");
        assert_eq!(response["id"], id);
        response
    }

    /// Convenience: tools/call and parse the inner JSON text content.
    fn tool_call(&mut self, name: &str, arguments: Value) -> (bool, Value) {
        let response = self.call(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let result = &response["result"];
        let is_error = result["isError"].as_bool().unwrap_or(false);
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        let inner: Value = serde_json::from_str(text).unwrap_or(Value::String(text.to_string()));
        (is_error, inner)
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn initialize_returns_instructions_and_server_info() {
    let mut client = McpClient::start(&[]);
    let response = client.call("initialize", json!({}));
    let result = &response["result"];
    assert_eq!(result["serverInfo"]["name"], "hiver-cli");
    assert_eq!(result["protocolVersion"], "2024-11-05");
    let instructions = result["instructions"].as_str().unwrap();
    assert!(instructions.contains("hiver-cli MCP server"));
    assert!(!instructions.contains("__VERSION__"));
}

#[test]
fn tools_list_has_core_with_always_load_and_no_auth_tools() {
    let mut client = McpClient::start(&[]);
    let response = client.call("tools/list", json!({}));
    let tools = response["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for core in [
        "tools_search",
        "meta_version",
        "meta_status",
        "inboxes_list",
        "conversations_list",
    ] {
        assert!(names.contains(&core), "missing {core}");
        let tool = tools.iter().find(|t| t["name"] == core).unwrap();
        assert_eq!(tool["_meta"]["anthropic/alwaysLoad"], true);
    }
    assert!(names.contains(&"conversations_update"));
    assert!(names.contains(&"raw_call"));
    for name in &names {
        assert!(
            !name.starts_with("auth_")
                && !name.starts_with("config_")
                && !name.starts_with("skill_"),
            "credential tool exposed: {name}"
        );
    }
}

#[test]
fn tools_search_drills_down_to_input_schema() {
    let mut client = McpClient::start(&[]);
    // Catalog level.
    let (err, catalog) = client.tool_call("tools_search", json!({}));
    assert!(!err);
    assert!(catalog["categories"].as_array().unwrap().len() >= 5);
    // Category level.
    let (err, category) = client.tool_call("tools_search", json!({"category": "conversations"}));
    assert!(!err);
    let actions = category["actions"].as_array().unwrap();
    assert!(actions.iter().any(|a| a["name"] == "update"));
    // Action level: carries mcp_tool_name + input_schema + http traceability.
    let (err, action) = client.tool_call(
        "tools_search",
        json!({"category": "conversations", "action": "update"}),
    );
    assert!(!err);
    assert_eq!(action["mcp_tool_name"], "conversations_update");
    assert_eq!(action["http"]["method"], "PATCH");
    let schema = &action["input_schema"];
    assert_eq!(schema["type"], "object");
    assert!(schema["properties"]["status"]["enum"].is_array());
    assert!(schema["properties"]["inbox"].is_object());
    assert_eq!(schema["required"][0], "conversation_id");
    // Search level.
    let (err, found) = client.tool_call("tools_search", json!({"search": "draft"}));
    assert!(!err);
    assert!(
        found["actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["category"] == "drafts")
    );
}

#[test]
fn tools_call_dispatches_subprocess_to_mock_api() {
    let server = MockServer::start(vec![CannedResponse::json(
        200,
        r#"{"data":{"results":[{"id":"101"}],"pagination":{"next_page":null}}}"#,
    )]);
    let mut client = McpClient::start(&[
        ("HIVER_BASE_URL", &server.base_url),
        ("HIVER_API_KEY", "test-key"),
    ]);
    let (err, result) = client.tool_call("inboxes_list", json!({}));
    assert!(!err, "unexpected error: {result}");
    assert_eq!(result["results"][0]["id"], "101");
    let requests = server.finish();
    assert_eq!(requests[0].header("authorization"), Some("Bearer test-key"));
}

#[test]
fn tools_call_maps_arguments_to_flags_and_inbox() {
    let server = MockServer::start(vec![CannedResponse::json(200, r#"{"data":{"id":"42"}}"#)]);
    let mut client =
        McpClient::start(&[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")]);
    let (err, _) = client.tool_call(
        "conversations_update",
        json!({
            "conversation_id": "42",
            "inbox": "343",
            // "closed" is a tolerated alias; the wire value is "close".
            "status": "closed",
            "apply_tags": "x,y",
        }),
    );
    assert!(!err);
    let requests = server.finish();
    assert_eq!(requests[0].method, "PATCH");
    assert_eq!(requests[0].path, "/inboxes/343/conversations/42");
    let body: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert_eq!(body["status"]["name"], "close");
    assert_eq!(body["tags"]["to_apply"], json!(["x", "y"]));
}

#[test]
fn tools_call_propagates_cli_errors_as_is_error() {
    let mut client = McpClient::start(&[
        ("HIVER_API_KEY", "k"),
        ("HIVER_INBOX_ID", ""),
        ("HOME", "/nonexistent-hiver-test"),
        ("XDG_CONFIG_HOME", "/nonexistent-hiver-test"),
    ]);
    // No inbox resolvable anywhere → user_error from the subprocess.
    let (err, inner) = client.tool_call("users_list", json!({}));
    assert!(err);
    assert_eq!(inner["kind"], "user_error");
}

#[test]
fn unknown_tool_and_unknown_argument_are_soft_errors() {
    let mut client = McpClient::start(&[]);
    let (err, msg) = client.tool_call("bogus_tool", json!({}));
    assert!(err);
    assert!(msg.as_str().unwrap().contains("unknown tool"));
    let (err, msg) = client.tool_call("meta_version", json!({"nope": 1}));
    assert!(err);
    assert!(msg.as_str().unwrap().contains("unknown argument"));
}

#[test]
fn meta_version_via_subprocess() {
    let mut client = McpClient::start(&[]);
    let (err, result) = client.tool_call("meta_version", json!({}));
    assert!(!err);
    assert_eq!(
        result["version"].as_str().unwrap(),
        env!("CARGO_PKG_VERSION")
    );
}

#[test]
fn ping_and_unknown_method() {
    let mut client = McpClient::start(&[]);
    let response = client.call("ping", json!({}));
    assert!(response["result"].is_object());
    let response = client.call("bogus/method", json!({}));
    assert_eq!(response["error"]["code"], -32601);
}
