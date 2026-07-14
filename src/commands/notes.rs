//! `hiver notes list <conversation_id>` — internal notes + activity feed.
//!
//! EXPERIMENTAL. Hiver's public REST API does not expose internal notes or
//! the activity feed; they live on the browser-session-authenticated
//! endpoint `POST v2.hiverhq.com/gx/ext/refresh-thread-notes` (httpOnly
//! cookie + CSRF). A headless CLI can't call it directly, so this command
//! routes through the local `hiver bridge` daemon + companion browser
//! extension, which replays the call via Hiver's own `grexit.HiverAxios`.
//!
//! Prerequisites: `hiver bridge` running, the hiver-cli extension loaded in
//! Chrome, and a Hiver Gmail tab open. Undocumented/unsupported.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "notes",
        name: "list",
        summary: "List internal notes + activity of a conversation (via the bridge). EXPERIMENTAL.",
        description: "Fetches the unified notes/activity feed of a conversation from Hiver's \
                  INTERNAL service, through the local `hiver bridge` + browser extension \
                  (the extension relays via Hiver's grexit in a Gmail tab, which signs the \
                  call with the session cookies + CSRF). Accepts a Hiver conversation id \
                  (resolved to its Gmail thread id via the public API) or a Gmail thread id \
                  directly. Requires `hiver bridge` running, the extension loaded, and a Hiver \
                  Gmail tab open. Undocumented/unsupported.",
        params: &[ParamSpec {
            name: "conversation_id",
            kind: ParamKind::String,
            required: true,
            default: None,
            allowed: &[],
            description: "Hiver conversation id or Gmail thread id.",
        }],
        examples: &[ExampleSpec {
            cmd: "hiver notes list 572048423 --inbox 4789",
            explanation: "Notes + activity of a conversation (bridge must be running).",
        }],
        returns: "{conversation_id, gmail_thread_id, count, items: [{kind: note|event, ...}]}",
        errors: &[
            ErrorSpec {
                kind: "user_error",
                when: "No inbox resolved (flag/env/config).",
            },
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, no extension connected, or no Gmail tab open.",
            },
        ],
        http: Some(("POST", "/refresh-thread-notes")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "notes",
        name: "add",
        summary: "Add an internal note to a conversation (via the bridge). EXPERIMENTAL.",
        description: "Posts an internal note (visible only to agents) to a conversation, through \
                  the local `hiver bridge` + browser extension. Accepts a Hiver conversation \
                  id or a Gmail thread id. Requires the bridge running, the extension loaded, \
                  and a Hiver Gmail tab open. Undocumented/unsupported.",
        params: &[
            ParamSpec {
                name: "conversation_id",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Hiver conversation id or Gmail thread id.",
            },
            ParamSpec {
                name: "content",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Note body (HTML allowed).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver notes add 572048423 'On attend le retour du client.' --inbox 4789",
            explanation: "Add an internal note (bridge must be running).",
        }],
        returns: "The created note",
        errors: &[
            ErrorSpec {
                kind: "user_error",
                when: "No inbox resolved (flag/env/config).",
            },
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, no extension connected, or no Gmail tab open.",
            },
        ],
        http: Some(("POST", "/notes/addNote")),
        inbox_scoped: true,
    },
];

#[derive(Subcommand, Debug)]
pub enum NotesCmd {
    /// List internal notes + activity of a conversation (via the bridge).
    List { conversation_id: String },
    /// Add an internal note to a conversation (via the bridge).
    Add {
        conversation_id: String,
        content: String,
    },
}

pub fn run(cmd: &NotesCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    match cmd {
        NotesCmd::List { conversation_id } => list(ctx, conversation_id),
        NotesCmd::Add {
            conversation_id,
            content,
        } => add(ctx, conversation_id, content),
    }
}

/// Body for `POST /notes/addNote`. Public for tests.
pub fn add_note_body(content: &str, gmail_thread_id: &str) -> Value {
    json!({
        "content": content,
        "x_gm_thrid": gmail_thread_id,
        "email": "",
        "cv_view_on": 1,
        "userids": [],
        "allNotify": false,
    })
}

fn add(ctx: &Ctx, conversation_id: &str, content: &str) -> Result<Reply, CliError> {
    let inbox = ctx.inbox()?;
    let email = ctx.cfg.user_email.as_deref();
    let gmail_thread_id = resolve_gmail_thread_id(ctx, inbox, conversation_id)?;
    let data = crate::commands::bridge::call(
        &ctx.cfg.bridge_url,
        "POST",
        "/notes/addNote",
        add_note_body(content, &gmail_thread_id),
        email,
        ctx.cfg.timeout,
    )?;
    Ok(Reply::Wrapped(Some(data)))
}

/// Resolve a conversation id to its Gmail thread id (hex). A purely numeric
/// id is a Hiver conversation id → looked up via the public API; a value
/// with hex letters is already a Gmail thread id and used as-is.
fn resolve_gmail_thread_id(
    ctx: &Ctx,
    inbox: &str,
    conversation_id: &str,
) -> Result<String, CliError> {
    if conversation_id.chars().all(|c| c.is_ascii_digit()) {
        let client = ctx.client()?;
        let conv = client.get(
            &format!("inboxes/{inbox}/conversations/{conversation_id}"),
            &[],
        )?;
        extract_gmail_thread_id(&conv).ok_or_else(|| {
            CliError::api(format!(
                "could not resolve gmail_thread_id for conversation {conversation_id}"
            ))
        })
    } else {
        Ok(conversation_id.to_string())
    }
}

fn list(ctx: &Ctx, conversation_id: &str) -> Result<Reply, CliError> {
    let inbox = ctx.inbox()?;
    // The content-script relay fills the source-user email from grexit; a
    // configured user_email (if any) is passed as a hint/override.
    let email = ctx.cfg.user_email.as_deref();
    let gmail_thread_id = resolve_gmail_thread_id(ctx, inbox, conversation_id)?;

    // The extension defaults `email` to grexit.USEREMAIL when left empty.
    let params = json!({
        "x_gm_thrid": gmail_thread_id,
        "email": "",
        "cv_view_on": 1,
        "fromprevpane": 0,
        "from_client_xgm_gthrdid": gmail_thread_id,
        "message_id": "",
        "timestamp": 0,
    });
    let raw = crate::commands::bridge::call(
        &ctx.cfg.bridge_url,
        "POST",
        "/refresh-thread-notes",
        params,
        email,
        ctx.cfg.timeout,
    )?;

    let all = raw
        .get("all_notes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let items: Vec<Value> = all.iter().map(normalize_item).collect();
    let value = json!({
        "conversation_id": conversation_id,
        "gmail_thread_id": gmail_thread_id,
        "count": items.len(),
        "items": items,
    });
    Ok(Reply::Wrapped(Some(value)))
}

/// `conversations get` returns an array in `data` (or an object); pull the
/// gmail_thread_id out of either shape.
fn extract_gmail_thread_id(conv: &Value) -> Option<String> {
    let obj = match conv {
        Value::Array(a) => a.first()?,
        other => other,
    };
    obj.get("gmail_thread_id")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Normalize one `all_notes` entry into a stable {kind, ...} shape.
fn normalize_item(n: &Value) -> Value {
    let get = |k: &str| n.get(k).and_then(Value::as_str).unwrap_or("");
    let at = n
        .get("created_at")
        .and_then(|c| c.get("date").and_then(Value::as_str).or_else(|| c.as_str()))
        .unwrap_or("");
    // Author: prefer full_name (enriched), else compose first + last name.
    // System/automation events carry a "New null" sentinel (split across
    // first_name="New", last_name="null") — surface those as no author.
    let author: Option<String> = {
        let full = get("full_name");
        let composed = if !full.is_empty() {
            full.to_string()
        } else {
            format!("{} {}", get("first_name"), get("last_name"))
        };
        let cleaned = composed
            .split_whitespace()
            .filter(|w| !w.eq_ignore_ascii_case("null"))
            .collect::<Vec<_>>()
            .join(" ");
        if cleaned.is_empty() || cleaned == "New" {
            None
        } else {
            Some(cleaned)
        }
    };
    if n.get("type").and_then(Value::as_str) == Some("notes") {
        json!({
            "kind": "note",
            "author": author,
            "text": get("content"),
            "at": at,
            "pinned": n.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        })
    } else {
        json!({
            "kind": "event",
            "event": get("user_event"),
            "target": get("content"),
            "eventtype": get("eventtype"),
            "author": author,
            "at": at,
            "mailbox_id": n.get("sm_id"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_gmail_thread_id_from_array() {
        let conv = json!([{ "id": 1, "gmail_thread_id": "19f1794932576747" }]);
        assert_eq!(
            extract_gmail_thread_id(&conv).as_deref(),
            Some("19f1794932576747")
        );
    }

    #[test]
    fn extracts_gmail_thread_id_from_object() {
        let conv = json!({ "gmail_thread_id": "abc123" });
        assert_eq!(extract_gmail_thread_id(&conv).as_deref(), Some("abc123"));
    }

    #[test]
    fn normalizes_note_entry_composing_author_from_first_last() {
        let n = json!({
            "type": "notes",
            "content": "Il n'y a rien à faire.",
            "first_name": "Jean-Moïse",
            "last_name": "Rochat",
            "created_at": { "date": "2026-06-30 08:58:19" },
            "pinned": null
        });
        let v = normalize_item(&n);
        assert_eq!(v["kind"], "note");
        assert_eq!(v["text"], "Il n'y a rien à faire.");
        assert_eq!(v["author"], "Jean-Moïse Rochat");
        assert_eq!(v["at"], "2026-06-30 08:58:19");
        assert_eq!(v["pinned"], false);
    }

    #[test]
    fn full_name_takes_precedence_over_first_last() {
        let n = json!({
            "type": "notes", "content": "x",
            "full_name": "Phoebe Buffay", "first_name": "P", "last_name": "B"
        });
        assert_eq!(normalize_item(&n)["author"], "Phoebe Buffay");
    }

    #[test]
    fn add_note_body_shape() {
        assert_eq!(
            add_note_body("hello", "19f17949"),
            json!({
                "content": "hello",
                "x_gm_thrid": "19f17949",
                "email": "",
                "cv_view_on": 1,
                "userids": [],
                "allNotify": false,
            })
        );
    }

    #[test]
    fn normalizes_event_entry_and_drops_system_author() {
        let n = json!({
            "type": "history",
            "eventtype": "toplevel",
            "user_event": "conversation received in",
            "content": "Hiver-support",
            "first_name": "New",
            "last_name": "null",
            "created_at": { "date": "2026-06-30 08:11:20" },
            "sm_id": 4789
        });
        let v = normalize_item(&n);
        assert_eq!(v["kind"], "event");
        assert_eq!(v["event"], "conversation received in");
        assert_eq!(v["target"], "Hiver-support");
        assert_eq!(v["mailbox_id"], 4789);
        assert!(v["author"].is_null());
    }
}
