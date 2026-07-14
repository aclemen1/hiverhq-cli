use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::VERSION;
use crate::commands::{
    Ctx, auth, bridge, config_cmd, conversations, drafts, ext, inboxes, mcp, meta, notes, raw,
    schema_cmd, skill, tags, users,
};
use crate::config;
use crate::error::{CliError, ErrorKind};
use crate::output::{Format, Reply, print_err, print_reply};

#[derive(Parser, Debug)]
#[command(
    name = "hiver",
    version = VERSION,
    about = "AI-native CLI + MCP server for the Hiver HQ shared-inbox REST API",
    long_about = None,
)]
struct Cli {
    /// Output format. Defaults to `json` for action commands (the AI-native
    /// envelope contract), `text` for meta-CLI commands (`version`,
    /// `skill show`, `auth *`, `config *`).
    #[arg(long, global = true)]
    format: Option<Format>,

    /// Inbox id for inbox-scoped commands. Resolution: this flag >
    /// HIVER_INBOX_ID env > `default_inbox` in the config file.
    #[arg(long, global = true)]
    inbox: Option<String>,

    /// Per-request HTTP timeout in seconds.
    #[arg(long, global = true, default_value_t = 30.0)]
    timeout: f64,

    /// Disable the bounded 429 backoff (single attempt). For scripts
    /// implementing their own retry policy.
    #[arg(long, global = true)]
    no_retry: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Print the CLI version (= embedded skill version — they ship together).
    Version,

    /// Snapshot of the CLI wiring: key source (redacted), default inbox,
    /// base URL. Pass --ping to also probe the live API (costs one request).
    Status {
        /// Also probe the API with GET /inboxes?limit=10.
        #[arg(long)]
        ping: bool,
    },

    /// API key management (set / status / clear). Never pass keys as argv.
    #[command(subcommand)]
    Auth(auth::AuthCmd),

    /// CLI configuration (default_inbox).
    #[command(subcommand)]
    Config(config_cmd::ConfigCmd),

    /// Shared inboxes: list, get.
    #[command(subcommand)]
    Inboxes(inboxes::InboxesCmd),

    /// Inbox members: list, search by exact email.
    #[command(subcommand)]
    Users(users::UsersCmd),

    /// Inbox tags: list, search, create.
    #[command(subcommand)]
    Tags(tags::TagsCmd),

    /// Conversations: list, get, update (status/assignee/tags) + sugar
    /// verbs (close, open, pend, assign, tag, untag).
    #[command(subcommand)]
    Conversations(conversations::ConversationsCmd),

    /// Shared drafts: prepare a reply for a teammate to review and send.
    #[command(subcommand)]
    Drafts(DraftsCmd),

    /// EXPERIMENTAL: internal notes + activity feed of a conversation,
    /// via the `hiver bridge` daemon + browser extension.
    #[command(subcommand)]
    Notes(notes::NotesCmd),

    /// EXPERIMENTAL: relay an arbitrary internal call through the bridge
    /// (escape hatch, CLI-only). See `hiver bridge`.
    #[command(subcommand)]
    Ext(ext::ExtCmd),

    /// Run the local bridge daemon (WebSocket) that connects the CLI to the
    /// hiver-cli browser extension for internal endpoints. EXPERIMENTAL.
    Bridge {
        /// Address to listen on (default 127.0.0.1:8765).
        #[arg(long, default_value = bridge::DEFAULT_BRIDGE_ADDR)]
        addr: String,
    },

    /// Call any Hiver API method+path (escape hatch).
    Raw(raw::RawCmd),

    /// Self-describing command catalog (3-level drill-down).
    Schema(schema_cmd::SchemaCmd),

    /// Embedded agent skill (show / install).
    #[command(subcommand)]
    Skill(skill::SkillCmd),

    /// Run as an MCP (Model Context Protocol) server over stdio.
    /// Configure the client with `claude mcp add hiver -- hiver mcp`.
    Mcp,
}

#[derive(Subcommand, Debug)]
enum DraftsCmd {
    /// Create a shared draft reply on a conversation.
    Create(drafts::DraftsCreateCmd),
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let format = cli.format;
    match dispatch(cli) {
        Ok(reply) => {
            print_reply(reply, format);
            ExitCode::from(0)
        }
        Err(err) => {
            print_err(&err, format.unwrap_or(Format::Json));
            // 1 for recoverable user errors, 2 for everything else
            // (clap itself exits 2 on parse errors).
            match err.kind {
                ErrorKind::UserError => ExitCode::from(1),
                _ => ExitCode::from(2),
            }
        }
    }
}

fn dispatch(cli: Cli) -> Result<Reply, CliError> {
    // MCP: long-running stdio server; never returns through the reply path.
    if matches!(cli.command, Command::Mcp) {
        let code = mcp::run()?;
        std::process::exit(code);
    }
    // Bridge: long-running WebSocket daemon; same early-exit treatment.
    if let Command::Bridge { addr } = &cli.command {
        let code = bridge::run(addr)?;
        std::process::exit(code);
    }

    let cfg = config::resolve(cli.inbox.as_deref(), cli.timeout)?;
    let ctx = Ctx {
        cfg,
        retry_enabled: !cli.no_retry,
    };

    match cli.command {
        Command::Version => Ok(meta::version_reply()),
        Command::Status { ping } => meta::status(&ctx, ping),
        Command::Auth(cmd) => auth::run(&cmd, &ctx),
        Command::Config(cmd) => config_cmd::run(&cmd),
        Command::Inboxes(cmd) => inboxes::run(&cmd, &ctx),
        Command::Users(cmd) => users::run(&cmd, &ctx),
        Command::Tags(cmd) => tags::run(&cmd, &ctx),
        Command::Conversations(cmd) => conversations::run(&cmd, &ctx),
        Command::Drafts(DraftsCmd::Create(cmd)) => drafts::create(&cmd, &ctx),
        Command::Notes(cmd) => notes::run(&cmd, &ctx),
        Command::Ext(cmd) => ext::run(&cmd, &ctx),
        Command::Raw(cmd) => raw::run(&cmd, &ctx),
        Command::Schema(cmd) => schema_cmd::run(&cmd).map(|v| Reply::Wrapped(Some(v))),
        Command::Skill(cmd) => skill::run(&cmd),
        Command::Mcp => unreachable!("Mcp handled before this match"),
        Command::Bridge { .. } => unreachable!("Bridge handled before this match"),
    }
}
