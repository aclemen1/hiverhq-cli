//! API key management: `hiver auth set / status / clear`.
//!
//! The key is read from a TTY prompt (echo suppressed via `stty -echo`)
//! or from stdin with `--stdin`. It is never accepted on the command
//! line and never printed unredacted.

use std::io::{BufRead, IsTerminal, Write, stderr, stdin};

use clap::Subcommand;
use serde_json::json;

use crate::commands::Ctx;
use crate::config::{self, KeySource};
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "auth",
        name: "set",
        summary: "Store the Hiver API key in ~/.config/hiver-cli/config.json (0600).",
        description: "Prompts for the key on the terminal (echo off), or reads one line \
                      from stdin with --stdin. The key is created by a Hiver admin under \
                      Admin panel > Developer settings > Create app. Never pass keys as \
                      command-line arguments.",
        params: &[ParamSpec {
            name: "--stdin",
            kind: ParamKind::Bool,
            required: false,
            default: Some("false"),
            allowed: &[],
            description: "Read the key from stdin instead of prompting the terminal.",
        }],
        examples: &[
            ExampleSpec {
                cmd: "hiver auth set",
                explanation: "Interactive prompt (echo suppressed).",
            },
            ExampleSpec {
                cmd: "op read op://vault/hiver/apikey | hiver auth set --stdin",
                explanation: "Pipe the key from a secret manager.",
            },
        ],
        returns: "{stored: true, path, redacted}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "The key is empty, or stdin is a TTY without --stdin being usable.",
        }],
        http: None,
        inbox_scoped: false,
    },
    ActionSpec {
        category: "auth",
        name: "status",
        summary: "Show where the API key comes from (env / config / none), redacted.",
        description: "Never prints the key itself — only its source and last 4 characters.",
        params: &[],
        examples: &[ExampleSpec {
            cmd: "hiver auth status",
            explanation: "Check key configuration.",
        }],
        returns: "{configured, source, redacted, config_path}",
        errors: &[],
        http: None,
        inbox_scoped: false,
    },
    ActionSpec {
        category: "auth",
        name: "clear",
        summary: "Remove the API key from the config file (other settings kept).",
        description: "Does not touch the HIVER_API_KEY environment variable.",
        params: &[],
        examples: &[ExampleSpec {
            cmd: "hiver auth clear",
            explanation: "Forget the stored key.",
        }],
        returns: "{cleared}",
        errors: &[],
        http: None,
        inbox_scoped: false,
    },
];

#[derive(Subcommand, Debug)]
pub enum AuthCmd {
    /// Store the API key in the config file (prompt or --stdin; never argv).
    Set {
        /// Read the key from stdin instead of prompting the terminal.
        #[arg(long)]
        stdin: bool,
    },
    /// Show where the API key comes from (redacted).
    Status,
    /// Remove the API key from the config file.
    Clear,
}

pub fn run(cmd: &AuthCmd, ctx: &Ctx) -> Result<Reply, CliError> {
    match cmd {
        AuthCmd::Set { stdin } => set(*stdin),
        AuthCmd::Status => status(ctx),
        AuthCmd::Clear => clear(),
    }
}

fn set(from_stdin: bool) -> Result<Reply, CliError> {
    let key = if from_stdin || !stdin().is_terminal() {
        let mut line = String::new();
        stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| CliError::user(format!("cannot read key from stdin: {e}")))?;
        line.trim().to_string()
    } else {
        prompt_hidden("Hiver API key: ")?
    };
    if key.is_empty() {
        return Err(CliError::user("empty API key — nothing stored."));
    }
    let mut cfg = config::load()?;
    cfg.api_key = Some(key.clone());
    let path = config::save(&cfg)?;
    Ok(Reply::Adaptive {
        value: json!({
            "stored": true,
            "path": path.display().to_string(),
            "redacted": config::redact(&key),
        }),
        text: format!(
            "stored API key {} in {}\n",
            config::redact(&key),
            path.display()
        ),
        default_text: true,
    })
}

fn status(ctx: &Ctx) -> Result<Reply, CliError> {
    let cfg = &ctx.cfg;
    let value = json!({
        "configured": cfg.api_key.is_some(),
        "source": cfg.key_source,
        "redacted": cfg.api_key.as_deref().map(config::redact),
        "config_path": config::config_path().display().to_string(),
    });
    let text = match (&cfg.api_key, cfg.key_source) {
        (Some(k), KeySource::Env) => {
            format!("api key {} (from HIVER_API_KEY)\n", config::redact(k))
        }
        (Some(k), _) => format!(
            "api key {} (from {})\n",
            config::redact(k),
            config::config_path().display()
        ),
        (None, _) => "no api key configured (set HIVER_API_KEY or run `hiver auth set`)\n".into(),
    };
    Ok(Reply::Adaptive {
        value,
        text,
        default_text: true,
    })
}

fn clear() -> Result<Reply, CliError> {
    let mut cfg = config::load()?;
    let had_key = cfg.api_key.take().is_some();
    config::save(&cfg)?;
    Ok(Reply::Adaptive {
        value: json!({ "cleared": had_key }),
        text: if had_key {
            "api key removed from config\n".into()
        } else {
            "no api key was stored\n".into()
        },
        default_text: true,
    })
}

/// Prompt on the controlling terminal with echo suppressed. Uses
/// `stty -echo` (POSIX) rather than a raw-mode crate — good enough for a
/// single secret line and keeps the dependency tree flat.
fn prompt_hidden(prompt: &str) -> Result<String, CliError> {
    eprint!("{prompt}");
    stderr().flush().ok();
    let stty = |arg: &str| {
        std::process::Command::new("stty")
            .arg(arg)
            .stdin(std::process::Stdio::inherit())
            .status()
    };
    let echo_off = stty("-echo").map(|s| s.success()).unwrap_or(false);
    let mut line = String::new();
    let read = stdin().lock().read_line(&mut line);
    if echo_off {
        stty("echo").ok();
        eprintln!();
    }
    read.map_err(|e| CliError::user(format!("cannot read key: {e}")))?;
    Ok(line.trim().to_string())
}
