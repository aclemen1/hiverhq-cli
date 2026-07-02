//! `hiver tags list / search / create` — /inboxes/{id}/tags[...].

use clap::Subcommand;
use serde_json::json;

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::pagination::{PAGE_PARAMS, PageArgs, fetch_list};
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "tags",
        name: "list",
        summary: "List the tags of the inbox.",
        description: "Paginated. Tags carry {id, name, color_code, type}.",
        params: PAGE_PARAMS,
        examples: &[ExampleSpec {
            cmd: "hiver tags list --inbox 343",
            explanation: "Tags of inbox 343.",
        }],
        returns: "{results: [Tag], pagination: {next_page}}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "No inbox resolved (flag/env/config).",
        }],
        http: Some(("GET", "/inboxes/{inbox_id}/tags")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "tags",
        name: "search",
        summary: "Search inbox tags by name.",
        description: "Search before creating: avoids duplicate tags.",
        params: &[ParamSpec {
            name: "name",
            kind: ParamKind::String,
            required: true,
            default: None,
            allowed: &[],
            description: "Tag name to search for.",
        }],
        examples: &[ExampleSpec {
            cmd: "hiver tags search Priority --inbox 343",
            explanation: "Find tags named 'Priority'.",
        }],
        returns: "{results: [Tag]}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "No inbox resolved (flag/env/config).",
        }],
        http: Some(("GET", "/inboxes/{inbox_id}/tags/search")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "tags",
        name: "create",
        summary: "Create a tag in the inbox.",
        description: "Run `hiver tags search` first to avoid duplicates.",
        params: &[
            ParamSpec {
                name: "name",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Tag name.",
            },
            ParamSpec {
                name: "--color",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Hex color code, e.g. #ce93d8.",
            },
            ParamSpec {
                name: "--description",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Tag description.",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver tags create Urgent --color '#e53935' --inbox 343",
            explanation: "Create a red 'Urgent' tag.",
        }],
        returns: "Tag {id, name, color_code, ...}",
        errors: &[ErrorSpec {
            kind: "api_error",
            when: "The API rejects the tag (e.g. duplicate name).",
        }],
        http: Some(("POST", "/inboxes/{inbox_id}/tags")),
        inbox_scoped: true,
    },
];

#[derive(Subcommand, Debug)]
pub enum TagsCmd {
    /// List the tags of the inbox.
    List {
        #[command(flatten)]
        page: PageArgs,
    },
    /// Search inbox tags by name.
    Search { name: String },
    /// Create a tag in the inbox.
    Create {
        name: String,
        /// Hex color code, e.g. '#ce93d8'.
        #[arg(long)]
        color: Option<String>,
        /// Tag description.
        #[arg(long)]
        description: Option<String>,
    },
}

pub fn run(cmd: &TagsCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    let inbox = ctx.inbox()?;
    let client = ctx.client()?;
    let value = match cmd {
        TagsCmd::List { page } => fetch_list(&client, &format!("inboxes/{inbox}/tags"), &[], page)?,
        TagsCmd::Search { name } => client.get(
            &format!("inboxes/{inbox}/tags/search"),
            &[("name", name.clone())],
        )?,
        TagsCmd::Create {
            name,
            color,
            description,
        } => {
            let mut body = json!({ "name": name });
            if let Some(c) = color {
                body["color_hexcode"] = json!(c);
            }
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            client.post_json(&format!("inboxes/{inbox}/tags"), &body)?
        }
    };
    Ok(Reply::Wrapped(Some(value)))
}
