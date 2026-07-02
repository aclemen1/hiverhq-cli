//! `hiver users list / search` — GET /inboxes/{id}/users[/search].

use clap::Subcommand;

use crate::commands::Ctx;
use crate::error::CliError;
use crate::output::Reply;
use crate::pagination::{PAGE_PARAMS, PageArgs, fetch_list};
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "users",
        name: "list",
        summary: "List the members of the inbox.",
        description: "Paginated. Users carry {id, first_name, last_name, email, is_joined}.",
        params: PAGE_PARAMS,
        examples: &[ExampleSpec {
            cmd: "hiver users list --inbox 343",
            explanation: "Members of inbox 343.",
        }],
        returns: "{results: [User], pagination: {next_page}}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "No inbox resolved (flag/env/config).",
        }],
        http: Some(("GET", "/inboxes/{inbox_id}/users")),
        inbox_scoped: true,
    },
    ActionSpec {
        category: "users",
        name: "search",
        summary: "Find an inbox member by exact email match.",
        description: "Useful to validate an assignee before `conversations assign`.",
        params: &[ParamSpec {
            name: "email",
            kind: ParamKind::String,
            required: true,
            default: None,
            allowed: &[],
            description: "Email address (exact match).",
        }],
        examples: &[ExampleSpec {
            cmd: "hiver users search p.buffay@friends.com --inbox 343",
            explanation: "Look up one member by email.",
        }],
        returns: "{results: [User]}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "No inbox resolved (flag/env/config).",
        }],
        http: Some(("GET", "/inboxes/{inbox_id}/users/search")),
        inbox_scoped: true,
    },
];

#[derive(Subcommand, Debug)]
pub enum UsersCmd {
    /// List the members of the inbox.
    List {
        #[command(flatten)]
        page: PageArgs,
    },
    /// Find an inbox member by exact email match.
    Search { email: String },
}

pub fn run(cmd: &UsersCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    let inbox = ctx.inbox()?;
    let client = ctx.client()?;
    let value = match cmd {
        UsersCmd::List { page } => {
            fetch_list(&client, &format!("inboxes/{inbox}/users"), &[], page)?
        }
        UsersCmd::Search { email } => client.get(
            &format!("inboxes/{inbox}/users/search"),
            &[("email", email.clone())],
        )?,
    };
    Ok(Reply::Wrapped(Some(value)))
}
