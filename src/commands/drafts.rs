//! `hiver drafts create` — POST /inboxes/{id}/conversations/shared-drafts.
//!
//! Creates a shared draft (a reply prepared for teammates to review/send).
//! Anchoring: pass the Gmail message id of the source user's copy of the
//! message being replied to (from `conversations get`), or the Hiver
//! message id. Attachments are not supported yet (the upstream wire
//! format is undocumented); `--attach` fails with a clear message.

use clap::{ArgGroup, Args};
use serde_json::json;

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[ActionSpec {
    category: "drafts",
    name: "create",
    summary: "Create a shared draft reply on a conversation.",
    description: "Anchor the draft with --gmail-message-id (the id of the source user's \
                  copy of the message you reply to, from `conversations get`) or \
                  --hiver-message-id — exactly one of the two. If the source user's \
                  Gmail id is unavailable, the global SMTP Message-ID header value \
                  works as a fallback for --gmail-message-id.",
    params: &[
        ParamSpec {
            name: "--body",
            kind: ParamKind::String,
            required: true,
            default: None,
            allowed: &[],
            description: "Draft body (HTML allowed).",
        },
        ParamSpec {
            name: "--gmail-message-id",
            kind: ParamKind::String,
            required: false,
            default: None,
            allowed: &[],
            description: "Gmail message id to reply to (source user scoped). \
                          Mutually exclusive with --hiver-message-id.",
        },
        ParamSpec {
            name: "--hiver-message-id",
            kind: ParamKind::String,
            required: false,
            default: None,
            allowed: &[],
            description: "Hiver message id to reply to. Mutually exclusive with \
                          --gmail-message-id.",
        },
        ParamSpec {
            name: "--reply-type",
            kind: ParamKind::Enum,
            required: false,
            default: Some("reply"),
            allowed: &["reply", "reply-all", "forward"],
            description: "Kind of reply the draft is.",
        },
    ],
    examples: &[ExampleSpec {
        cmd: "hiver drafts create --body '<p>On it!</p>' --gmail-message-id 19cfee91188070f8",
        explanation: "Draft a reply on the message (default inbox).",
    }],
    returns: "Created draft",
    errors: &[
        ErrorSpec {
            kind: "user_error",
            when: "Neither or both of --gmail-message-id / --hiver-message-id given, \
                   or --attach is used (not yet supported).",
        },
        ErrorSpec {
            kind: "api_error",
            when: "Unknown message id (HTTP 404) or malformed body.",
        },
    ],
    http: Some(("POST", "/inboxes/{inbox_id}/conversations/shared-drafts")),
    inbox_scoped: true,
}];

#[derive(Args, Debug)]
#[command(group(
    ArgGroup::new("anchor")
        .required(true)
        .args(["gmail_message_id", "hiver_message_id"])
))]
pub struct DraftsCreateCmd {
    /// Draft body (HTML allowed).
    #[arg(long)]
    pub body: String,

    /// Gmail message id to reply to (source user scoped).
    #[arg(long)]
    pub gmail_message_id: Option<String>,

    /// Hiver message id to reply to.
    #[arg(long)]
    pub hiver_message_id: Option<String>,

    /// Kind of reply the draft is.
    #[arg(long, default_value = "reply", value_parser = ["reply", "reply-all", "forward"])]
    pub reply_type: String,

    /// File to attach (repeatable). NOT YET SUPPORTED.
    #[arg(long)]
    pub attach: Vec<std::path::PathBuf>,
}

pub fn create(cmd: &DraftsCreateCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    if !cmd.attach.is_empty() {
        return Err(CliError::user(
            "--attach is not yet supported (the upstream attachment format is \
             undocumented). Create the draft without attachments for now.",
        ));
    }
    let inbox = ctx.inbox()?;
    let client = ctx.client()?;
    let mut body = json!({
        "body": cmd.body,
        "reply_type": cmd.reply_type,
    });
    if let Some(id) = &cmd.gmail_message_id {
        body["gmail_message_id"] = json!(id);
    }
    if let Some(id) = &cmd.hiver_message_id {
        body["hiver_message_id"] = json!(id);
    }
    let value = client.post_json(
        &format!("inboxes/{inbox}/conversations/shared-drafts"),
        &body,
    )?;
    Ok(Reply::Wrapped(Some(value)))
}
