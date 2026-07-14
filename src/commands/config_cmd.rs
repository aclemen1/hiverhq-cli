//! CLI configuration: `hiver config set / show / unset`.
//!
//! Only non-secret settings live here (the API key has its own `auth`
//! verbs). Allowed keys: `default_inbox`.

use clap::Subcommand;
use serde_json::json;

use crate::config;
use crate::error::CliError;
use crate::output::Reply;
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

const ALLOWED_KEYS: &[&str] = &["default_inbox", "user_email"];

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "config",
        name: "set",
        summary: "Set a config value (allowed: default_inbox, user_email).",
        description: "default_inbox saves you from passing --inbox on every inbox-scoped \
                      command (find ids with `hiver inboxes list`). user_email is the \
                      source-user email used by the experimental bridge commands (notes).",
        params: &[
            ParamSpec {
                name: "key",
                kind: ParamKind::Enum,
                required: true,
                default: None,
                allowed: &["default_inbox", "user_email"],
                description: "Config key to set.",
            },
            ParamSpec {
                name: "value",
                kind: ParamKind::String,
                required: true,
                default: None,
                allowed: &[],
                description: "Value to store.",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver config set default_inbox 343",
            explanation: "Use inbox 343 by default.",
        }],
        returns: "{key, value, path}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "The key is not in the allowed set.",
        }],
        http: None,
        inbox_scoped: false,
    },
    ActionSpec {
        category: "config",
        name: "show",
        summary: "Show the config file contents (API key redacted).",
        description: "",
        params: &[],
        examples: &[ExampleSpec {
            cmd: "hiver config show",
            explanation: "Inspect the stored configuration.",
        }],
        returns: "{path, config}",
        errors: &[],
        http: None,
        inbox_scoped: false,
    },
    ActionSpec {
        category: "config",
        name: "unset",
        summary: "Remove a config value (allowed: default_inbox, user_email).",
        description: "",
        params: &[ParamSpec {
            name: "key",
            kind: ParamKind::Enum,
            required: true,
            default: None,
            allowed: &["default_inbox", "user_email"],
            description: "Config key to remove.",
        }],
        examples: &[ExampleSpec {
            cmd: "hiver config unset default_inbox",
            explanation: "Stop using a default inbox.",
        }],
        returns: "{key, removed}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "The key is not in the allowed set.",
        }],
        http: None,
        inbox_scoped: false,
    },
];

#[derive(Subcommand, Debug)]
pub enum ConfigCmd {
    /// Set a config value (allowed: default_inbox).
    Set { key: String, value: String },
    /// Show the config file (API key redacted).
    Show,
    /// Remove a config value.
    Unset { key: String },
}

fn check_key(key: &str) -> Result<(), CliError> {
    if ALLOWED_KEYS.contains(&key) {
        Ok(())
    } else {
        Err(CliError::user(format!(
            "unknown config key '{key}'. Allowed: {}. (The API key is managed via `hiver auth`.)",
            ALLOWED_KEYS.join(", ")
        )))
    }
}

pub fn run(cmd: &ConfigCmd) -> Result<Reply, CliError> {
    match cmd {
        ConfigCmd::Set { key, value } => {
            check_key(key)?;
            let mut cfg = config::load()?;
            match key.as_str() {
                "default_inbox" => cfg.default_inbox = Some(value.clone()),
                "user_email" => cfg.user_email = Some(value.clone()),
                _ => unreachable!("check_key gates the set"),
            }
            let path = config::save(&cfg)?;
            Ok(Reply::Adaptive {
                value: json!({ "key": key, "value": value, "path": path.display().to_string() }),
                text: format!("{key} = {value}\n"),
                default_text: true,
            })
        }
        ConfigCmd::Show => {
            let cfg = config::load()?;
            let value = json!({
                "path": config::config_path().display().to_string(),
                "config": {
                    "api_key": cfg.api_key.as_deref().map(config::redact),
                    "default_inbox": cfg.default_inbox,
                    "user_email": cfg.user_email,
                },
            });
            let text = format!(
                "path: {}\napi_key: {}\ndefault_inbox: {}\nuser_email: {}\n",
                config::config_path().display(),
                cfg.api_key
                    .as_deref()
                    .map(config::redact)
                    .unwrap_or_else(|| "none".into()),
                cfg.default_inbox.as_deref().unwrap_or("none"),
                cfg.user_email.as_deref().unwrap_or("none"),
            );
            Ok(Reply::Adaptive {
                value,
                text,
                default_text: true,
            })
        }
        ConfigCmd::Unset { key } => {
            check_key(key)?;
            let mut cfg = config::load()?;
            let removed = match key.as_str() {
                "default_inbox" => cfg.default_inbox.take().is_some(),
                "user_email" => cfg.user_email.take().is_some(),
                _ => unreachable!("check_key gates the unset"),
            };
            config::save(&cfg)?;
            Ok(Reply::Adaptive {
                value: json!({ "key": key, "removed": removed }),
                text: format!("{key} unset\n"),
                default_text: true,
            })
        }
    }
}
