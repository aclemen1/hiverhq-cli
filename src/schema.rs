//! Static command catalog used by the `hiver schema` drill-down.
//!
//! Each `ActionSpec` documents one CLI action with the shape that an LLM (or a
//! human reading JSON) needs to call it correctly: typed params, defaults,
//! examples, possible error kinds, return type, and the upstream REST call it
//! wraps. The registry is the single source of truth; the `schema` subcommand
//! and the MCP `tools_search` tool both project it at three levels
//! (catalog, category, action).

use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    String,
    Integer,
    Bool,
    /// JSON value (object or array) passed as a string in the CLI.
    Json,
    /// Constrained string with a fixed set of allowed values.
    Enum,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ParamSpec {
    /// Either a positional name (`conversation_id`) or a long flag (`--status`).
    pub name: &'static str,
    pub kind: ParamKind,
    pub required: bool,
    /// Default value as it would appear in the CLI (or `None` when there's no default).
    pub default: Option<&'static str>,
    /// Allowed values for `ParamKind::Enum`; ignored otherwise.
    pub allowed: &'static [&'static str],
    pub description: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ExampleSpec {
    pub cmd: &'static str,
    pub explanation: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ErrorSpec {
    pub kind: &'static str,
    pub when: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ActionSpec {
    pub category: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub description: &'static str,
    pub params: &'static [ParamSpec],
    pub examples: &'static [ExampleSpec],
    pub returns: &'static str,
    pub errors: &'static [ErrorSpec],
    /// Upstream REST call this action wraps, e.g.
    /// `Some(("PATCH", "/inboxes/{inbox_id}/conversations/{conversation_id}"))`.
    /// `None` for CLI-internal actions (auth, config, skill, meta, schema).
    pub http: Option<(&'static str, &'static str)>,
    /// Whether the action consumes the resolved inbox context. Such actions
    /// accept the global `--inbox` flag (or HIVER_INBOX_ID / config
    /// default_inbox); the MCP inputSchema gains an optional `inbox` param.
    pub inbox_scoped: bool,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CategorySpec {
    pub name: &'static str,
    pub description: &'static str,
}

/// Categories declared in display order.
pub const CATEGORIES: &[CategorySpec] = &[
    CategorySpec {
        name: "inboxes",
        description: "Shared inboxes (the root Hiver entity: conversations, users and tags live in an inbox).",
    },
    CategorySpec {
        name: "conversations",
        description: "Email conversations in an inbox: list, read, and update status / assignee / tags \
                      (plus single-purpose sugar: close, open, pend, assign, tag, untag).",
    },
    CategorySpec {
        name: "notes",
        description: "EXPERIMENTAL: internal notes + activity feed of a conversation, via Hiver's \
                      undocumented internal service (needs a session token, not the API key).",
    },
    CategorySpec {
        name: "drafts",
        description: "Shared drafts: prepare a reply on a conversation for a teammate to review and send.",
    },
    CategorySpec {
        name: "tags",
        description: "Inbox tags: list, search by name, create.",
    },
    CategorySpec {
        name: "users",
        description: "Inbox members: list, search by exact email (e.g. to resolve an assignee).",
    },
    CategorySpec {
        name: "auth",
        description: "API key management (set / status / clear). Keys are stored in \
                      ~/.config/hiver-cli/config.json (0600) or come from HIVER_API_KEY.",
    },
    CategorySpec {
        name: "config",
        description: "CLI configuration (default_inbox) in ~/.config/hiver-cli/config.json.",
    },
    CategorySpec {
        name: "raw",
        description: "Raw API escape hatch: call any method+path relative to the base URL.",
    },
    CategorySpec {
        name: "ext",
        description: "EXPERIMENTAL: relay arbitrary INTERNAL calls through the `hiver bridge` \
                      + browser extension (grexit.HiverAxios). CLI-only escape hatch.",
    },
    CategorySpec {
        name: "skill",
        description: "Manage the embedded agent skill (show / install).",
    },
    CategorySpec {
        name: "meta",
        description: "Meta-CLI commands (version, status) — documented here so agents \
                      discovering the surface via `schema` can find them.",
    },
];

/// Aggregated registry. Each module that owns actions exposes them as a
/// `pub const ACTIONS: &[ActionSpec]` and we just chain the slices here.
pub fn registry() -> Vec<&'static ActionSpec> {
    let mut out: Vec<&'static ActionSpec> = Vec::new();
    for slice in [
        crate::commands::inboxes::ACTIONS,
        crate::commands::conversations::ACTIONS,
        crate::commands::notes::ACTIONS,
        crate::commands::ext::ACTIONS,
        crate::commands::drafts::ACTIONS,
        crate::commands::tags::ACTIONS,
        crate::commands::users::ACTIONS,
        crate::commands::auth::ACTIONS,
        crate::commands::config_cmd::ACTIONS,
        crate::commands::raw::ACTIONS,
        crate::commands::skill::ACTIONS,
        crate::commands::meta::ACTIONS,
    ] {
        out.extend(slice.iter());
    }
    out
}

pub fn category(name: &str) -> Option<&'static CategorySpec> {
    CATEGORIES.iter().find(|c| c.name == name)
}

pub fn actions_in(category: &str) -> Vec<&'static ActionSpec> {
    registry()
        .into_iter()
        .filter(|a| a.category == category)
        .collect()
}

pub fn find(category: &str, name: &str) -> Option<&'static ActionSpec> {
    registry()
        .into_iter()
        .find(|a| a.category == category && a.name == name)
}

/// Outcome of a `browse` call.
#[derive(Debug)]
pub enum BrowseResult {
    /// Level 0 with no search: just the categories (with action counts).
    Catalog(Value),
    /// Level 0 with a search regex: matching actions across all categories.
    Search(Value),
    /// Level 1: one category's actions (summary-level).
    Category(Value),
    /// Level 2: full ActionSpec for one action.
    Action(&'static ActionSpec, Value),
}

impl BrowseResult {
    pub fn into_value(self) -> Value {
        match self {
            Self::Catalog(v) | Self::Search(v) | Self::Category(v) | Self::Action(_, v) => v,
        }
    }
}

/// Shared drill-down used by both the CLI (`hiver schema`) and the MCP
/// server (`tools_search`). Single source of truth for surface discovery.
///
/// - `(None, None, None)` → catalog: categories (name, description, action_count).
/// - `(None, None, Some(re))` → search across category/name/summary.
/// - `(Some(cat), None, _)` → one category's actions (summary-level).
/// - `(Some(cat), Some(act), _)` → full ActionSpec.
pub fn browse(
    category_filter: Option<&str>,
    action_filter: Option<&str>,
    matcher: Option<&dyn Fn(&str) -> bool>,
) -> Result<BrowseResult, BrowseError> {
    match (category_filter, action_filter) {
        (None, None) => {
            if let Some(m) = matcher {
                let entries: Vec<Value> = registry()
                    .into_iter()
                    .filter(|a| m(a.category) || m(a.name) || m(a.summary))
                    .map(|a| {
                        json!({
                            "category": a.category,
                            "name": a.name,
                            "summary": a.summary,
                        })
                    })
                    .collect();
                Ok(BrowseResult::Search(json!({ "actions": entries })))
            } else {
                use std::collections::HashMap;
                let mut counts: HashMap<&str, usize> = HashMap::new();
                for a in registry() {
                    *counts.entry(a.category).or_insert(0) += 1;
                }
                let cats: Vec<Value> = CATEGORIES
                    .iter()
                    .map(|c| {
                        json!({
                            "name": c.name,
                            "description": c.description,
                            "action_count": counts.get(c.name).copied().unwrap_or(0),
                        })
                    })
                    .collect();
                Ok(BrowseResult::Catalog(json!({ "categories": cats })))
            }
        }
        (Some(cat), None) => {
            let actions = actions_in(cat);
            if actions.is_empty() && category(cat).is_none() {
                return Err(BrowseError::UnknownCategory(cat.to_string()));
            }
            let summarised: Vec<Value> = actions
                .iter()
                .map(|a| {
                    json!({
                        "name": a.name,
                        "summary": a.summary,
                        "param_count": a.params.len(),
                        "examples_count": a.examples.len(),
                    })
                })
                .collect();
            Ok(BrowseResult::Category(json!({
                "category": cat,
                "description": category(cat).map(|c| c.description),
                "actions": summarised,
            })))
        }
        (Some(cat), Some(act)) => {
            let action = find(cat, act)
                .ok_or_else(|| BrowseError::UnknownAction(cat.to_string(), act.to_string()))?;
            Ok(BrowseResult::Action(action, serialize_action(action)))
        }
        (None, Some(_)) => Err(BrowseError::ActionWithoutCategory),
    }
}

#[derive(Debug)]
pub enum BrowseError {
    UnknownCategory(String),
    UnknownAction(String, String),
    ActionWithoutCategory,
}

impl std::fmt::Display for BrowseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownCategory(c) => write!(
                f,
                "unknown category '{c}'. Run `hiver schema` to list categories."
            ),
            Self::UnknownAction(c, a) => write!(
                f,
                "unknown action '{c} {a}'. Run `hiver schema {c}` to list actions."
            ),
            Self::ActionWithoutCategory => {
                write!(f, "action filter requires a category filter")
            }
        }
    }
}

fn serialize_action(a: &ActionSpec) -> Value {
    let http = a
        .http
        .map(|(method, path)| json!({ "method": method, "path": path }));
    json!({
        "category": a.category,
        "name": a.name,
        "summary": a.summary,
        "description": a.description,
        "params": a.params,
        "examples": a.examples,
        "returns": a.returns,
        "errors": a.errors,
        "http": http,
        "inbox_scoped": a.inbox_scoped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_unique_category_name_pairs() {
        let mut seen = std::collections::HashSet::new();
        for a in registry() {
            assert!(
                seen.insert((a.category, a.name)),
                "duplicate action: {} {}",
                a.category,
                a.name
            );
        }
    }

    #[test]
    fn every_action_category_is_declared() {
        for a in registry() {
            assert!(
                category(a.category).is_some(),
                "action {} {} references undeclared category",
                a.category,
                a.name
            );
        }
    }

    #[test]
    fn every_category_has_actions() {
        for c in CATEGORIES {
            assert!(
                !actions_in(c.name).is_empty(),
                "category {} has no actions",
                c.name
            );
        }
    }

    #[test]
    fn enum_params_have_allowed_values() {
        for a in registry() {
            for p in a.params {
                if matches!(p.kind, ParamKind::Enum) {
                    assert!(
                        !p.allowed.is_empty(),
                        "enum param {} of {} {} has no allowed values",
                        p.name,
                        a.category,
                        a.name
                    );
                }
            }
        }
    }

    #[test]
    fn api_actions_have_http_traceability() {
        // CLI-internal categories are exempt.
        let internal = ["auth", "config", "skill", "meta"];
        for a in registry() {
            if internal.contains(&a.category) || (a.category, a.name) == ("raw", "call") {
                continue;
            }
            assert!(
                a.http.is_some(),
                "API action {} {} lacks http traceability",
                a.category,
                a.name
            );
        }
    }

    #[test]
    fn mcp_tool_names_are_valid() {
        let re = regex_lite::Regex::new("^[a-zA-Z0-9_]{1,64}$").unwrap();
        for a in registry() {
            let name = format!(
                "{}_{}",
                a.category.replace('-', "_"),
                a.name.replace('-', "_")
            );
            assert!(re.is_match(&name), "invalid MCP tool name: {name}");
        }
    }
}
