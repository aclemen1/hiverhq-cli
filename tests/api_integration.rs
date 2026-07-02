//! Black-box integration tests: real binary against the mock HTTP server.

mod support;

use serde_json::Value;
use support::{CannedResponse, MockServer, run_hiver};

fn envelope(stdout: &str) -> Value {
    serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("stdout is not a JSON envelope: {e}\nstdout: {stdout}");
    })
}

#[test]
fn inboxes_list_sends_bearer_and_unwraps_data() {
    let server = MockServer::start(vec![CannedResponse::json(
        200,
        r#"{"data":{"results":[{"id":"101","display_name":"Support"}],"pagination":{"next_page":null}}}"#,
    )]);
    let (stdout, _, code) = run_hiver(
        &["inboxes", "list"],
        &[
            ("HIVER_BASE_URL", &server.base_url),
            ("HIVER_API_KEY", "test-key-abcd"),
        ],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    let env = envelope(&stdout);
    assert_eq!(env["ok"], true);
    assert_eq!(env["result"]["results"][0]["id"], "101");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/inboxes");
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer test-key-abcd")
    );
    assert!(
        requests[0]
            .header("user-agent")
            .unwrap_or_default()
            .starts_with("hiver-cli/")
    );
}

#[test]
fn pagination_params_are_passed_through() {
    let server = MockServer::start(vec![CannedResponse::json(
        200,
        r#"{"data":{"results":[],"pagination":{"next_page":null}}}"#,
    )]);
    let (_, _, code) = run_hiver(
        &[
            "conversations",
            "list",
            "--inbox",
            "343",
            "--limit",
            "50",
            "--sort-order",
            "desc",
            "--next-page",
            "tok123",
        ],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    assert_eq!(
        requests[0].path,
        "/inboxes/343/conversations?limit=50&sort_order=desc&next_page=tok123"
    );
}

#[test]
fn all_flag_follows_next_page_tokens() {
    let server = MockServer::start(vec![
        CannedResponse::json(
            200,
            r#"{"data":{"results":[{"id":"1"},{"id":"2"}],"pagination":{"next_page":"t2"}}}"#,
        ),
        CannedResponse::json(
            200,
            r#"{"data":{"results":[{"id":"3"}],"pagination":{"next_page":null}}}"#,
        ),
    ]);
    let (stdout, _, code) = run_hiver(
        &["inboxes", "list", "--all"],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    let env = envelope(&stdout);
    assert_eq!(env["result"]["count"], 3);
    assert_eq!(env["result"]["pages_fetched"], 2);
    assert_eq!(env["result"]["truncated"], false);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].path, "/inboxes?limit=100");
    assert_eq!(requests[1].path, "/inboxes?limit=100&next_page=t2");
}

#[test]
fn rate_limit_429_retries_then_succeeds() {
    let server = MockServer::start(vec![
        CannedResponse::json(429, r#"{"Message":"slow down"}"#),
        CannedResponse::json(200, r#"{"data":{"id":"343"}}"#),
    ]);
    let (stdout, _, code) = run_hiver(
        &["inboxes", "get", "343"],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    assert_eq!(envelope(&stdout)["result"]["id"], "343");
    assert_eq!(requests.len(), 2, "expected one retry after the 429");
}

#[test]
fn rate_limit_429_with_no_retry_fails_immediately() {
    let server = MockServer::start(vec![CannedResponse::json(
        429,
        r#"{"Message":"slow down"}"#,
    )]);
    let (stdout, _, code) = run_hiver(
        &["--no-retry", "inboxes", "get", "343"],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(2));
    let env = envelope(&stdout);
    assert_eq!(env["ok"], false);
    assert_eq!(env["error"]["kind"], "rate_limited");
    assert_eq!(requests.len(), 1);
}

#[test]
fn http_401_maps_to_auth_error() {
    let server = MockServer::start(vec![CannedResponse::json(
        401,
        r#"{"errors":[{"message":"invalid token"}]}"#,
    )]);
    let (stdout, _, code) = run_hiver(
        &["inboxes", "list"],
        &[
            ("HIVER_BASE_URL", &server.base_url),
            ("HIVER_API_KEY", "bad"),
        ],
    );
    server.finish();
    assert_eq!(code, Some(2));
    let env = envelope(&stdout);
    assert_eq!(env["error"]["kind"], "auth_error");
    assert!(
        env["error"]["message"]
            .as_str()
            .unwrap()
            .contains("invalid token")
    );
    assert_eq!(env["error"]["status"], 401);
}

#[test]
fn conversations_update_builds_combined_patch_body() {
    let server = MockServer::start(vec![CannedResponse::json(200, r#"{"data":{"id":"42"}}"#)]);
    let (_, _, code) = run_hiver(
        &[
            "conversations",
            "update",
            "42",
            "--inbox",
            "343",
            "--status",
            "closed",
            "--assignee",
            "a@b.c",
            "--apply-tags",
            "x,y",
            "--remove-tags",
            "z",
            // NB: "closed" is normalised to the API's canonical "close".
        ],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    assert_eq!(requests[0].method, "PATCH");
    assert_eq!(requests[0].path, "/inboxes/343/conversations/42");
    assert_eq!(requests[0].header("content-type"), Some("application/json"));
    let body: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "status": {"name": "close"},
            "assignee": {"email": "a@b.c"},
            "tags": {"to_apply": ["x", "y"], "to_remove": ["z"]},
        })
    );
}

#[test]
fn sugar_verbs_build_the_right_patch_bodies() {
    let cases: Vec<(Vec<&str>, Value)> = vec![
        (
            vec!["conversations", "close", "42"],
            serde_json::json!({"status": {"name": "close"}}),
        ),
        (
            vec!["conversations", "assign", "42", "bob@co.io"],
            serde_json::json!({"assignee": {"email": "bob@co.io"}}),
        ),
        (
            vec!["conversations", "tag", "42", "Urgent", "Billing"],
            serde_json::json!({"tags": {"to_apply": ["Urgent", "Billing"]}}),
        ),
        (
            vec!["conversations", "untag", "42", "Urgent"],
            serde_json::json!({"tags": {"to_remove": ["Urgent"]}}),
        ),
    ];
    for (args, expected_body) in cases {
        let server = MockServer::start(vec![CannedResponse::json(200, r#"{"data":{}}"#)]);
        let mut full_args = args.clone();
        full_args.extend(["--inbox", "343"]);
        let (_, _, code) = run_hiver(
            &full_args,
            &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
        );
        let requests = server.finish();
        assert_eq!(code, Some(0), "args: {args:?}");
        let body: Value = serde_json::from_str(&requests[0].body).unwrap();
        assert_eq!(body, expected_body, "args: {args:?}");
    }
}

#[test]
fn drafts_create_posts_anchored_body() {
    let server = MockServer::start(vec![CannedResponse::json(200, r#"{"data":{"id":"d1"}}"#)]);
    let (_, _, code) = run_hiver(
        &[
            "drafts",
            "create",
            "--inbox",
            "343",
            "--body",
            "<p>hi</p>",
            "--gmail-message-id",
            "19cfee",
        ],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/inboxes/343/conversations/shared-drafts");
    let body: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert_eq!(body["body"], "<p>hi</p>");
    assert_eq!(body["reply_type"], "reply");
    assert_eq!(body["gmail_message_id"], "19cfee");
}

#[test]
fn users_search_urlencodes_email() {
    let server = MockServer::start(vec![CannedResponse::json(
        200,
        r#"{"data":{"results":[]}}"#,
    )]);
    let (_, _, code) = run_hiver(
        &[
            "users",
            "search",
            "p.buffay+x@friends.com",
            "--inbox",
            "343",
        ],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    assert_eq!(
        requests[0].path,
        "/inboxes/343/users/search?email=p.buffay%2Bx%40friends.com"
    );
}

#[test]
fn raw_call_passes_method_path_query_and_body() {
    let server = MockServer::start(vec![CannedResponse::json(200, r#"{"data":{"ok":1}}"#)]);
    let (_, _, code) = run_hiver(
        &[
            "raw",
            "POST",
            "inboxes/343/tags",
            "--query",
            "a=b",
            "--body",
            r#"{"name":"T"}"#,
        ],
        &[("HIVER_BASE_URL", &server.base_url), ("HIVER_API_KEY", "k")],
    );
    let requests = server.finish();
    assert_eq!(code, Some(0));
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/inboxes/343/tags?a=b");
    assert_eq!(requests[0].body, r#"{"name":"T"}"#);
}

#[test]
fn missing_key_yields_auth_error_without_network() {
    let (stdout, _, code) = run_hiver(
        &["inboxes", "list"],
        &[
            ("HIVER_API_KEY", ""),
            ("HIVER_BASE_URL", "http://127.0.0.1:1"),
            // Isolate from any real ~/.config/hiver-cli/config.json.
            ("HOME", "/nonexistent-hiver-test"),
            ("XDG_CONFIG_HOME", "/nonexistent-hiver-test"),
        ],
    );
    assert_eq!(code, Some(2));
    let env = envelope(&stdout);
    assert_eq!(env["error"]["kind"], "auth_error");
}

#[test]
fn update_without_fields_is_a_user_error() {
    let (stdout, _, code) = run_hiver(
        &["conversations", "update", "42", "--inbox", "343"],
        &[
            ("HIVER_API_KEY", "k"),
            ("HIVER_BASE_URL", "http://127.0.0.1:1"),
        ],
    );
    assert_eq!(code, Some(1));
    let env = envelope(&stdout);
    assert_eq!(env["error"]["kind"], "user_error");
}
