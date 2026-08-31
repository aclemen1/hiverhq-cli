//! `hiver conversations ...` — list, get, update, and the single-purpose
//! sugar verbs (close/open/pend/assign/tag/untag) that all wrap
//! PATCH /inboxes/{inbox_id}/conversations/{conversation_id}.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::pagination::{PAGE_PARAMS, PageArgs, fetch_list};
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

const CONV_ID: ParamSpec = ParamSpec {
    name: "conversation_id",
    kind: ParamKind::String,
    required: true,
    default: None,
    allowed: &[],
    description: "Hiver conversation id OR Gmail thread id (both accepted).",
};

const NO_INBOX: ErrorSpec = ErrorSpec {
    kind: "user_error",
    when: "No inbox resolved (flag/env/config).",
};

const NOT_FOUND: ErrorSpec = ErrorSpec {
    kind: "api_error",
    when: "Unknown conversation id (HTTP 404).",
};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "conversations",
        name: "list",
        summary: "List conversations in the inbox.",
        description: "Paginated. Conversations carry {id, status, assignee, tag_ids, \
                      gmail_thread_id, private_permalink, public_permalink}. The Gmail \
                      thread ids are scoped to the shared mailbox's source user and can \
                      be fed back into `conversations get`.",
        params: PAGE_PARAMS,
        examples: &[
            ExampleSpec {
                cmd: "hiver conversations list --inbox 343",
                explanation: "First page of conversations.",
            },
            ExampleSpec {
                cmd: "hiver conversations list --sort-order desc --limit 50",
                explanation: "50 most recent (default inbox).",
            },
        ],
        returns: "{results: [Conversation], pagination: {next_page}}",
        errors: &[NO_INBOX],
        http: Some(("GET", "/inboxes/{inbox_id}/conversations")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "get",
        summary: "Get one conversation (accepts Hiver id or Gmail thread id).",
        description: "Returns the full conversation including messages with their Gmail \
                      message ids — needed by `drafts create`.",
        params: &[CONV_ID],
        examples: &[ExampleSpec {
            cmd: "hiver conversations get 234232 --inbox 343",
            explanation: "Fetch one conversation.",
        }],
        returns: "Conversation (full, with messages)",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some(("GET", "/inboxes/{inbox_id}/conversations/{conversation_id}")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "update",
        summary: "Update status / assignee / tags of a conversation (combinable).",
        description: "The general form behind the sugar verbs. At least one of --status, \
                      --assignee, --apply-tags, --remove-tags is required; they can be \
                      combined into a single API call (counts once against the rate limit).",
        params: &[
            CONV_ID,
            ParamSpec {
                name: "--status",
                kind: ParamKind::Enum,
                required: false,
                default: None,
                allowed: &["open", "close", "pending"],
                description: "New status ('closed' is accepted as an alias of 'close'; \
                              the API also reports the state as 'close').",
            },
            ParamSpec {
                name: "--assignee",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Assignee email (must be an inbox member — see `users search`).",
            },
            ParamSpec {
                name: "--apply-tags",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Comma-separated tags to apply.",
            },
            ParamSpec {
                name: "--remove-tags",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Comma-separated tags to remove.",
            },
        ],
        examples: &[
            ExampleSpec {
                cmd: "hiver conversations update 234232 --status closed --apply-tags resolved",
                explanation: "Close and tag in one call.",
            },
            ExampleSpec {
                cmd: "hiver conversations update 234232 --assignee p.buffay@friends.com",
                explanation: "Assign to a teammate.",
            },
        ],
        returns: "Updated conversation summary",
        errors: &[
            NO_INBOX,
            NOT_FOUND,
            ErrorSpec {
                kind: "user_error",
                when: "None of --status/--assignee/--apply-tags/--remove-tags given.",
            },
        ],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "close",
        summary: "Set a conversation's status to closed.",
        description: "Sugar for `conversations update --status closed`.",
        params: &[CONV_ID],
        examples: &[ExampleSpec {
            cmd: "hiver conversations close 234232",
            explanation: "Close a conversation (default inbox).",
        }],
        returns: "Updated conversation summary",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "open",
        summary: "Set a conversation's status to open (reopen).",
        description: "Sugar for `conversations update --status open`.",
        params: &[CONV_ID],
        examples: &[ExampleSpec {
            cmd: "hiver conversations open 234232",
            explanation: "Reopen a conversation.",
        }],
        returns: "Updated conversation summary",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "pend",
        summary: "Set a conversation's status to pending.",
        description: "Sugar for `conversations update --status pending`.",
        params: &[CONV_ID],
        examples: &[ExampleSpec {
            cmd: "hiver conversations pend 234232",
            explanation: "Mark as pending.",
        }],
        returns: "Updated conversation summary",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "assign",
        summary: "Assign a conversation to an inbox member by email.",
        description: "Sugar for `conversations update --assignee <email>`. Validate the \
                      email with `users search` if unsure.",
        params: &[
            CONV_ID,
            ParamSpec {
                name: "email",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Assignee email (inbox member).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver conversations assign 234232 p.buffay@friends.com",
            explanation: "Assign to Phoebe.",
        }],
        returns: "Updated conversation summary",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "tag",
        summary: "Apply one or more tags to a conversation.",
        description: "Sugar for `conversations update --apply-tags`.",
        params: &[
            CONV_ID,
            ParamSpec {
                name: "tags",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "One or more tags (space-separated positionals).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver conversations tag 234232 Urgent Billing",
            explanation: "Apply two tags.",
        }],
        returns: "Updated conversation summary",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "untag",
        summary: "Remove one or more tags from a conversation.",
        description: "Sugar for `conversations update --remove-tags`.",
        params: &[
            CONV_ID,
            ParamSpec {
                name: "tags",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "One or more tags (space-separated positionals).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver conversations untag 234232 Urgent",
            explanation: "Remove a tag.",
        }],
        returns: "Updated conversation summary",
        errors: &[NO_INBOX, NOT_FOUND],
        http: Some((
            "PATCH",
            "/inboxes/{inbox_id}/conversations/{conversation_id}",
        )),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "follow",
        summary: "Follow a conversation (get notified of activity). EXPERIMENTAL, via bridge.",
        description: "Internal endpoint (not in the public API): routed through the local \
                      `hiver bridge` + browser extension. Requires the bridge running, the \
                      extension loaded, and a Hiver Gmail tab open. Undocumented/unsupported.",
        params: &[CONV_ID],
        examples: &[ExampleSpec {
            cmd: "hiver conversations follow 234232",
            explanation: "Follow a conversation (bridge must be running).",
        }],
        returns: "Follow result",
        errors: &[
            NO_INBOX,
            NOT_FOUND,
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, or no extension/Gmail tab connected.",
            },
        ],
        http: Some(("PUT", "/follow")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "unfollow",
        summary: "Stop following a conversation. EXPERIMENTAL, via bridge.",
        description: "Internal endpoint (not in the public API): routed through the local \
                      `hiver bridge` + browser extension. Requires the bridge running, the \
                      extension loaded, and a Hiver Gmail tab open. Undocumented/unsupported.",
        params: &[CONV_ID],
        examples: &[ExampleSpec {
            cmd: "hiver conversations unfollow 234232",
            explanation: "Unfollow a conversation (bridge must be running).",
        }],
        returns: "Unfollow result",
        errors: &[
            NO_INBOX,
            NOT_FOUND,
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, or no extension/Gmail tab connected.",
            },
        ],
        http: Some(("DELETE", "/unfollow")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "conversations",
        name: "add-to-inbox",
        summary: "Add an existing Gmail thread to a shared inbox. EXPERIMENTAL, via bridge.",
        description: "Makes a Gmail conversation appear in a shared inbox it isn't in yet \
                      (Hiver's 'add to shared mailbox'). Internal endpoint via the bridge — the \
                      public API has no such operation. The argument is the Gmail THREAD id \
                      (hex, e.g. from the Gmail URL or `conversations list`.gmail_thread_id); \
                      the thread must live in the mailbox of the browser's logged-in Hiver user. \
                      This is a SHARED-INBOX write visible to the whole team: requires --yes. \
                      After the add, the conversation is addressable by the returned \
                      `conversation_id` (its Hiver id) — NOT by the input thread id, which is \
                      re-scoped in the target inbox and 404s on `get`.",
        params: &[
            ParamSpec {
                name: "gmail_thread_id",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Gmail thread id (hex).",
            },
            ParamSpec {
                name: "--to",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Target inbox id (from `hiver inboxes list`).",
            },
            ParamSpec {
                name: "--yes",
                kind: ParamKind::Bool,
                required: false,
                default: Some("false"),
                allowed: &[],
                description: "Confirm this shared-inbox write (required).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver conversations add-to-inbox 19f1794932576747 --to 5007 --yes",
            explanation: "Add a thread to inbox 5007 (bridge must be running).",
        }],
        returns: "{action: added, inbox_id, conversation_id (Hiver id, addressable), addressable_via, note, raw}",
        errors: &[
            ErrorSpec {
                kind: "user_error",
                when: "--yes not passed (shared-inbox write requires confirmation).",
            },
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, or no extension/Gmail tab connected.",
            },
        ],
        http: Some(("POST", "/sm/{inbox_id}/threads/{gmail_thread_id}/add")),
        inbox_scoped: false,
    },
    ActionSpec {
        category: "conversations",
        name: "remove-from-inbox",
        summary: "Remove a Gmail thread from a shared inbox. EXPERIMENTAL, via bridge.",
        description: "The inverse of add-to-inbox: detaches a conversation from a shared inbox \
                      (it stays in any other inbox it belongs to). Internal endpoint via the \
                      bridge. SHARED-INBOX write visible to the team: requires --yes.",
        params: &[
            ParamSpec {
                name: "gmail_thread_id",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Gmail thread id (hex).",
            },
            ParamSpec {
                name: "--from",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Inbox id to remove it from.",
            },
            ParamSpec {
                name: "--yes",
                kind: ParamKind::Bool,
                required: false,
                default: Some("false"),
                allowed: &[],
                description: "Confirm this shared-inbox write (required).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver conversations remove-from-inbox 19f1794932576747 --from 5007 --yes",
            explanation: "Remove a thread from inbox 5007.",
        }],
        returns: "The internal remove result",
        errors: &[
            ErrorSpec {
                kind: "user_error",
                when: "--yes not passed.",
            },
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, or no extension/Gmail tab connected.",
            },
        ],
        http: Some(("POST", "/sm/{inbox_id}/threads/{gmail_thread_id}/remove")),
        inbox_scoped: false,
    },
    ActionSpec {
        category: "conversations",
        name: "move",
        summary: "Move a Gmail thread to a shared inbox (add to target, optionally remove from source). EXPERIMENTAL, via bridge.",
        description: "Convenience over add-to-inbox (+ remove-from-inbox): adds the thread to \
                      --to, and if --from is given, removes it from --from. Internal endpoints \
                      via the bridge. SHARED-INBOX write visible to the team: requires --yes.",
        params: &[
            ParamSpec {
                name: "gmail_thread_id",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Gmail thread id (hex).",
            },
            ParamSpec {
                name: "--to",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Target inbox id.",
            },
            ParamSpec {
                name: "--from",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Source inbox id to remove it from (optional).",
            },
            ParamSpec {
                name: "--yes",
                kind: ParamKind::Bool,
                required: false,
                default: Some("false"),
                allowed: &[],
                description: "Confirm this shared-inbox write (required).",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver conversations move 19f1794932576747 --to 5007 --from 4789 --yes",
            explanation: "Move a thread from inbox 4789 to 5007.",
        }],
        returns: "{moved, to, from, conversation_id (Hiver id, addressable), addressable_via, note, add, remove?}",
        errors: &[
            ErrorSpec {
                kind: "user_error",
                when: "--yes not passed.",
            },
            ErrorSpec {
                kind: "network_error",
                when: "The bridge daemon is not running, or no extension/Gmail tab connected.",
            },
        ],
        http: Some((
            "POST",
            "/sm/{to}/threads/{gmail_thread_id}/add (+ remove from {from})",
        )),
        inbox_scoped: false,
    },
];

#[derive(Subcommand, Debug)]
pub enum ConversationsCmd {
    /// List conversations in the inbox.
    List {
        #[command(flatten)]
        page: PageArgs,
    },
    /// Get one conversation (accepts Hiver id or Gmail thread id).
    Get { conversation_id: String },
    /// Update status / assignee / tags (combinable, one API call).
    Update {
        conversation_id: String,
        /// New status ('closed' is accepted as an alias of 'close').
        #[arg(long, value_parser = ["open", "close", "closed", "pending"])]
        status: Option<String>,
        /// Assignee email (must be an inbox member).
        #[arg(long)]
        assignee: Option<String>,
        /// Comma-separated tags to apply.
        #[arg(long, value_delimiter = ',')]
        apply_tags: Vec<String>,
        /// Comma-separated tags to remove.
        #[arg(long, value_delimiter = ',')]
        remove_tags: Vec<String>,
    },
    /// Set status to closed.
    Close { conversation_id: String },
    /// Set status to open (reopen).
    Open { conversation_id: String },
    /// Set status to pending.
    Pend { conversation_id: String },
    /// Assign to an inbox member by email.
    Assign {
        conversation_id: String,
        email: String,
    },
    /// Apply one or more tags.
    Tag {
        conversation_id: String,
        #[arg(required = true)]
        tags: Vec<String>,
    },
    /// Remove one or more tags.
    Untag {
        conversation_id: String,
        #[arg(required = true)]
        tags: Vec<String>,
    },
    /// Follow a conversation (EXPERIMENTAL, via the bridge).
    Follow { conversation_id: String },
    /// Stop following a conversation (EXPERIMENTAL, via the bridge).
    Unfollow { conversation_id: String },
    /// Add an existing Gmail thread to a shared inbox (EXPERIMENTAL, via the bridge).
    AddToInbox {
        /// Gmail thread id (hex).
        gmail_thread_id: String,
        /// Target inbox id.
        #[arg(long)]
        to: String,
        /// Confirm this shared-inbox write (required).
        #[arg(long)]
        yes: bool,
    },
    /// Remove a Gmail thread from a shared inbox (EXPERIMENTAL, via the bridge).
    RemoveFromInbox {
        /// Gmail thread id (hex).
        gmail_thread_id: String,
        /// Inbox id to remove it from.
        #[arg(long)]
        from: String,
        /// Confirm this shared-inbox write (required).
        #[arg(long)]
        yes: bool,
    },
    /// Move a Gmail thread to a shared inbox (EXPERIMENTAL, via the bridge).
    Move {
        /// Gmail thread id (hex).
        gmail_thread_id: String,
        /// Target inbox id.
        #[arg(long)]
        to: String,
        /// Source inbox id to remove it from (optional).
        #[arg(long)]
        from: Option<String>,
        /// Confirm this shared-inbox write (required).
        #[arg(long)]
        yes: bool,
    },
}

/// Parse an id as a JSON number when possible (the internal follow API
/// expects `gmailunit_id` as a number), else keep it as a string.
fn id_value(id: &str) -> Value {
    id.parse::<i64>()
        .map(Value::from)
        .unwrap_or_else(|_| json!(id))
}

/// Body for `PUT /follow`. Public for tests.
pub fn follow_body(gmailunit_id: &str, g_threadid: &str) -> Value {
    json!({ "gmailunit_id": id_value(gmailunit_id), "g_threadid": g_threadid, "email": "" })
}

/// Body for `DELETE /unfollow`. Public for tests.
pub fn unfollow_body(gmailunit_id: &str, g_threadid: &str) -> Value {
    json!({
        "conversation_id_list": [{ "gmailunit_id": id_value(gmailunit_id), "g_threadid": g_threadid }],
        "email": "",
    })
}

/// Body for the internal `POST /sm/{inbox}/threads/{thread}/add|remove`
/// (add/remove a thread to/from a shared mailbox). `email` is filled by the
/// bridge relay from grexit.USEREMAIL. Public for tests.
pub fn sm_thread_body() -> Value {
    json!({ "fromprevpane": 0, "cv_view_on": 1, "email": "" })
}

/// The Hiver conversation id from an add/remove response — the id the
/// conversation is addressable by afterwards (`gmailunit_id`, top-level or
/// under refresh_thread_data). The INPUT Gmail thread id is re-scoped per
/// the target inbox's source user and 404s on `conversations get`.
pub fn hiver_conv_id(data: &Value) -> Option<String> {
    let v = data.get("gmailunit_id").cloned().or_else(|| {
        data.get("refresh_thread_data")
            .and_then(|r| r.get("gmailunit_id"))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .cloned()
    })?;
    match v {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s),
        _ => None,
    }
}

const RESCOPE_NOTE: &str = "Address the conversation by conversation_id (its Hiver id). The \
    input Gmail thread id is re-scoped in the target inbox and returns 404 on `conversations get`; \
    the true witness of a successful move is the inbox's Gmail labels.";

/// Wrap an add/remove bridge response with the addressable Hiver id + guidance.
fn membership_result(inbox_id: &str, action: &str, data: Value) -> Value {
    let cid = hiver_conv_id(&data);
    let addressable = cid
        .as_ref()
        .map(|c| format!("hiver conversations get {c} --inbox {inbox_id}"));
    json!({
        "action": action,
        "inbox_id": inbox_id,
        "conversation_id": cid,
        "addressable_via": addressable,
        "note": RESCOPE_NOTE,
        "raw": data,
    })
}

/// Confirmation gate for shared-inbox writes (visible to the whole team).
fn require_yes(yes: bool, action: &str) -> Result<(), CliError> {
    if yes {
        Ok(())
    } else {
        Err(CliError::user(format!(
            "`conversations {action}` writes to a SHARED inbox, visible to the whole team. \
             Re-run with --yes to confirm."
        )))
    }
}

/// Extract `(gmailunit_id, gmail_thread_id)` from a `conversations get`
/// result (array-in-data or object). Public for tests.
pub fn extract_ids(conv: &Value) -> Option<(String, String)> {
    let obj = match conv {
        Value::Array(a) => a.first()?,
        other => other,
    };
    let id = match obj.get("id")? {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return None,
    };
    let thr = obj
        .get("gmail_thread_id")
        .and_then(Value::as_str)?
        .to_string();
    Some((id, thr))
}

/// Resolve a conversation's `(gmailunit_id, gmail_thread_id)` via the public
/// API (accepts a Hiver id or a Gmail thread id as input).
fn resolve_ids(
    client: &crate::api::HiverClient,
    inbox: &str,
    conversation_id: &str,
) -> Result<(String, String), CliError> {
    let conv = client.get(
        &format!("inboxes/{inbox}/conversations/{conversation_id}"),
        &[],
    )?;
    extract_ids(&conv).ok_or_else(|| {
        CliError::api(format!(
            "could not resolve ids for conversation {conversation_id}"
        ))
    })
}

/// Build the PATCH body from the update fields. Public so tests can
/// assert the exact wire shape.
pub fn patch_body(
    status: Option<&str>,
    assignee: Option<&str>,
    apply_tags: &[String],
    remove_tags: &[String],
) -> Result<Value, CliError> {
    let mut body = serde_json::Map::new();
    if let Some(s) = status {
        // The API's canonical value is "close" (verified live + official
        // docs); accept the natural "closed" as an input alias.
        let s = if s == "closed" { "close" } else { s };
        body.insert("status".into(), json!({ "name": s }));
    }
    if let Some(a) = assignee {
        body.insert("assignee".into(), json!({ "email": a }));
    }
    if !apply_tags.is_empty() || !remove_tags.is_empty() {
        let mut tags = serde_json::Map::new();
        if !apply_tags.is_empty() {
            tags.insert("to_apply".into(), json!(apply_tags));
        }
        if !remove_tags.is_empty() {
            tags.insert("to_remove".into(), json!(remove_tags));
        }
        body.insert("tags".into(), Value::Object(tags));
    }
    if body.is_empty() {
        return Err(CliError::user(
            "nothing to update: pass at least one of --status, --assignee, \
             --apply-tags, --remove-tags.",
        ));
    }
    Ok(Value::Object(body))
}

pub fn run(cmd: &ConversationsCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    // Inbox-membership commands (bridge-backed) use --to/--from, not the
    // global --inbox, and must not require it. Handle them first.
    let bridge_call = |method: &str, path: String, body: Value| {
        crate::commands::bridge::call(
            &ctx.cfg.bridge_url,
            method,
            &path,
            body,
            ctx.cfg.user_email.as_deref(),
            ctx.cfg.timeout,
        )
    };
    match cmd {
        ConversationsCmd::AddToInbox {
            gmail_thread_id,
            to,
            yes,
        } => {
            require_yes(*yes, "add-to-inbox")?;
            let data = bridge_call(
                "POST",
                format!("/sm/{to}/threads/{gmail_thread_id}/add"),
                sm_thread_body(),
            )?;
            return Ok(Reply::Wrapped(Some(membership_result(to, "added", data))));
        }
        ConversationsCmd::RemoveFromInbox {
            gmail_thread_id,
            from,
            yes,
        } => {
            require_yes(*yes, "remove-from-inbox")?;
            let data = bridge_call(
                "POST",
                format!("/sm/{from}/threads/{gmail_thread_id}/remove"),
                sm_thread_body(),
            )?;
            return Ok(Reply::Wrapped(Some(membership_result(
                from, "removed", data,
            ))));
        }
        ConversationsCmd::Move {
            gmail_thread_id,
            to,
            from,
            yes,
        } => {
            require_yes(*yes, "move")?;
            let add = bridge_call(
                "POST",
                format!("/sm/{to}/threads/{gmail_thread_id}/add"),
                sm_thread_body(),
            )?;
            let conversation_id = hiver_conv_id(&add);
            let addressable = conversation_id
                .as_ref()
                .map(|c| format!("hiver conversations get {c} --inbox {to}"));
            let remove = match from {
                Some(from) => Some(bridge_call(
                    "POST",
                    format!("/sm/{from}/threads/{gmail_thread_id}/remove"),
                    sm_thread_body(),
                )?),
                None => None,
            };
            return Ok(Reply::Wrapped(Some(json!({
                "moved": true,
                "to": to,
                "from": from,
                "conversation_id": conversation_id,
                "addressable_via": addressable,
                "note": RESCOPE_NOTE,
                "add": add,
                "remove": remove,
            }))));
        }
        _ => {}
    }

    let inbox = ctx.inbox()?;
    let client = ctx.client()?;
    let patch = |cid: &str, body: Value| {
        client.patch_json(&format!("inboxes/{inbox}/conversations/{cid}"), &body)
    };
    let value = match cmd {
        ConversationsCmd::List { page } => fetch_list(
            &client,
            &format!("inboxes/{inbox}/conversations"),
            &[],
            page,
        )?,
        ConversationsCmd::Get { conversation_id } => client.get(
            &format!("inboxes/{inbox}/conversations/{conversation_id}"),
            &[],
        )?,
        ConversationsCmd::Update {
            conversation_id,
            status,
            assignee,
            apply_tags,
            remove_tags,
        } => patch(
            conversation_id,
            patch_body(
                status.as_deref(),
                assignee.as_deref(),
                apply_tags,
                remove_tags,
            )?,
        )?,
        ConversationsCmd::Close { conversation_id } => {
            patch(conversation_id, patch_body(Some("close"), None, &[], &[])?)?
        }
        ConversationsCmd::Open { conversation_id } => {
            patch(conversation_id, patch_body(Some("open"), None, &[], &[])?)?
        }
        ConversationsCmd::Pend { conversation_id } => patch(
            conversation_id,
            patch_body(Some("pending"), None, &[], &[])?,
        )?,
        ConversationsCmd::Assign {
            conversation_id,
            email,
        } => patch(conversation_id, patch_body(None, Some(email), &[], &[])?)?,
        ConversationsCmd::Tag {
            conversation_id,
            tags,
        } => patch(conversation_id, patch_body(None, None, tags, &[])?)?,
        ConversationsCmd::Untag {
            conversation_id,
            tags,
        } => patch(conversation_id, patch_body(None, None, &[], tags)?)?,
        ConversationsCmd::Follow { conversation_id } => {
            let (gid, thr) = resolve_ids(&client, inbox, conversation_id)?;
            crate::commands::bridge::call(
                &ctx.cfg.bridge_url,
                "PUT",
                "/follow",
                follow_body(&gid, &thr),
                ctx.cfg.user_email.as_deref(),
                ctx.cfg.timeout,
            )?
        }
        ConversationsCmd::Unfollow { conversation_id } => {
            let (gid, thr) = resolve_ids(&client, inbox, conversation_id)?;
            crate::commands::bridge::call(
                &ctx.cfg.bridge_url,
                "DELETE",
                "/unfollow",
                unfollow_body(&gid, &thr),
                ctx.cfg.user_email.as_deref(),
                ctx.cfg.timeout,
            )?
        }
        // Handled by the early-return block above (no global inbox needed).
        ConversationsCmd::AddToInbox { .. }
        | ConversationsCmd::RemoveFromInbox { .. }
        | ConversationsCmd::Move { .. } => unreachable!("handled before inbox resolution"),
    };
    Ok(Reply::Wrapped(Some(value)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_body_combines_fields() {
        let body = patch_body(Some("close"), Some("a@b.c"), &["x".into()], &["y".into()]).unwrap();
        assert_eq!(
            body,
            json!({
                "status": { "name": "close" },
                "assignee": { "email": "a@b.c" },
                "tags": { "to_apply": ["x"], "to_remove": ["y"] },
            })
        );
    }

    #[test]
    fn patch_body_normalizes_closed_alias() {
        let body = patch_body(Some("closed"), None, &[], &[]).unwrap();
        assert_eq!(body, json!({ "status": { "name": "close" } }));
    }

    #[test]
    fn patch_body_omits_empty_sections() {
        let body = patch_body(Some("open"), None, &[], &[]).unwrap();
        assert_eq!(body, json!({ "status": { "name": "open" } }));
    }

    #[test]
    fn patch_body_rejects_empty_update() {
        assert!(patch_body(None, None, &[], &[]).is_err());
    }

    #[test]
    fn extract_ids_from_array() {
        let conv = json!([{ "id": 572048423, "gmail_thread_id": "19f17949" }]);
        assert_eq!(
            extract_ids(&conv),
            Some(("572048423".into(), "19f17949".into()))
        );
    }

    #[test]
    fn follow_body_uses_numeric_gmailunit_id() {
        assert_eq!(
            follow_body("572048423", "19f17949"),
            json!({ "gmailunit_id": 572048423, "g_threadid": "19f17949", "email": "" })
        );
    }

    #[test]
    fn hiver_conv_id_from_top_level_and_nested() {
        assert_eq!(
            hiver_conv_id(&json!({ "gmailunit_id": 590414742 })).as_deref(),
            Some("590414742")
        );
        assert_eq!(
            hiver_conv_id(&json!({ "refresh_thread_data": { "gmailunit_id": [590414742] } }))
                .as_deref(),
            Some("590414742")
        );
        assert!(hiver_conv_id(&json!({ "nope": 1 })).is_none());
    }

    #[test]
    fn membership_result_surfaces_addressable_id() {
        let data =
            json!({ "gmailunit_id": 590414742, "refresh_thread_data": { "is_shared": true } });
        let v = membership_result("5007", "added", data);
        assert_eq!(v["action"], "added");
        assert_eq!(v["inbox_id"], "5007");
        assert_eq!(v["conversation_id"], "590414742");
        assert_eq!(
            v["addressable_via"],
            "hiver conversations get 590414742 --inbox 5007"
        );
        assert!(v["raw"]["gmailunit_id"] == 590414742);
    }

    #[test]
    fn sm_thread_body_shape() {
        assert_eq!(
            sm_thread_body(),
            json!({ "fromprevpane": 0, "cv_view_on": 1, "email": "" })
        );
    }

    #[test]
    fn require_yes_gates_writes() {
        assert!(require_yes(false, "add-to-inbox").is_err());
        assert!(require_yes(true, "add-to-inbox").is_ok());
        // The refusal message names the action and the confirmation flag.
        let e = require_yes(false, "move").unwrap_err();
        assert!(e.message.contains("move") && e.message.contains("--yes"));
    }

    #[test]
    fn unfollow_body_wraps_a_list() {
        assert_eq!(
            unfollow_body("42", "abc"),
            json!({
                "conversation_id_list": [{ "gmailunit_id": 42, "g_threadid": "abc" }],
                "email": "",
            })
        );
    }
}
