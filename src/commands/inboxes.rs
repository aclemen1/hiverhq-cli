//! `hiver inboxes list / get` — GET /inboxes, GET /inboxes/{id}.

use clap::Subcommand;

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::pagination::{PAGE_PARAMS, PageArgs, fetch_list};
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "inboxes",
        name: "list",
        summary: "List the shared inboxes visible to the API key.",
        description: "Paginated. This is where you find the inbox ids every other \
                      command needs (consider `hiver config set default_inbox <id>`).",
        params: PAGE_PARAMS,
        examples: &[
            ExampleSpec {
                cmd: "hiver inboxes list",
                explanation: "First page of inboxes.",
            },
            ExampleSpec {
                cmd: "hiver inboxes list --all",
                explanation: "Every inbox (auto-paginated).",
            },
        ],
        returns: "{results: [Inbox], pagination: {next_page}}",
        errors: &[ErrorSpec {
            kind: "auth_error",
            when: "Missing or rejected API key.",
        }],
        http: Some(("GET", "/inboxes")),
        inbox_scoped: false,
    },
    ActionSpec {
        category: "inboxes",
        name: "get",
        summary: "Get one inbox by id.",
        description: "",
        params: &[ParamSpec {
            name: "inbox_id",
            kind: ParamKind::String,
            required: true,
            default: None,
            allowed: &[],
            description: "Inbox id (from `hiver inboxes list`).",
        }],
        examples: &[ExampleSpec {
            cmd: "hiver inboxes get 343",
            explanation: "Fetch inbox 343.",
        }],
        returns: "Inbox {id, display_name, channel_type, email, ...}",
        errors: &[ErrorSpec {
            kind: "api_error",
            when: "Unknown inbox id (HTTP 404).",
        }],
        http: Some(("GET", "/inboxes/{inbox_id}")),
        inbox_scoped: false,
    },
];

#[derive(Subcommand, Debug)]
pub enum InboxesCmd {
    /// List the shared inboxes visible to the API key.
    List {
        #[command(flatten)]
        page: PageArgs,
    },
    /// Get one inbox by id.
    Get { inbox_id: String },
}

pub fn run(cmd: &InboxesCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    let client = ctx.client()?;
    let value = match cmd {
        InboxesCmd::List { page } => fetch_list(&client, "inboxes", &[], page)?,
        InboxesCmd::Get { inbox_id } => client.get(&format!("inboxes/{inbox_id}"), &[])?,
    };
    Ok(Reply::Wrapped(Some(value)))
}
