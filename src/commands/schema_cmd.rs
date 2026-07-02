//! `hiver schema [CATEGORY] [ACTION] [--search <regex>]` — 3-level
//! self-describing catalog drill-down over the ActionSpec registry.

use clap::Args;
use serde_json::Value;

use crate::error::CliError;
use crate::schema::{BrowseError, browse};

#[derive(Args, Debug)]
pub struct SchemaCmd {
    /// Category to drill into (e.g. conversations). Omit for the catalog.
    pub category: Option<String>,

    /// Action to fully describe (requires a category).
    pub action: Option<String>,

    /// Case-insensitive regex matched against category, name and summary.
    #[arg(long, conflicts_with_all = ["category", "action"])]
    pub search: Option<String>,
}

pub fn run(cmd: &SchemaCmd) -> Result<Value, CliError> {
    let matcher_re = match &cmd.search {
        Some(pattern) => Some(
            regex_lite::RegexBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .map_err(|e| CliError::user(format!("invalid --search regex: {e}")))?,
        ),
        None => None,
    };
    let matcher = matcher_re.as_ref().map(|re| move |s: &str| re.is_match(s));
    let result = browse(
        cmd.category.as_deref(),
        cmd.action.as_deref(),
        matcher.as_ref().map(|m| m as &dyn Fn(&str) -> bool),
    )
    .map_err(|e| match e {
        BrowseError::UnknownCategory(_)
        | BrowseError::UnknownAction(_, _)
        | BrowseError::ActionWithoutCategory => CliError::user(e.to_string()),
    })?;
    Ok(result.into_value())
}
