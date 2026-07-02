//! Shared pagination flags and list-fetching helpers.
//!
//! Hiver's list endpoints take `limit` (10-100, default 10), `sort_by`,
//! `sort_order` (asc|desc) and an opaque `next_page` resume token, and
//! reply with `{"results": [...], "pagination": {"next_page": <t|null>}}`.
//! `--all` auto-paginates at the client's 1 req/s pace, bounded by
//! `--max-items` (the daily quota is 5000 requests — a runaway loop is
//! expensive).

use clap::Args;
use serde_json::{Value, json};

use crate::api::HiverClient;
use crate::error::CliError;
use crate::schema::{ParamKind, ParamSpec};

/// Schema fragment shared by every `list` action (mirrors `PageArgs`).
pub const PAGE_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "--limit",
        kind: ParamKind::Integer,
        required: false,
        default: Some("10"),
        allowed: &[],
        description: "Results per page (10-100).",
    },
    ParamSpec {
        name: "--sort-by",
        kind: ParamKind::String,
        required: false,
        default: None,
        allowed: &[],
        description: "Sort field (passed through to the API).",
    },
    ParamSpec {
        name: "--sort-order",
        kind: ParamKind::Enum,
        required: false,
        default: Some("asc"),
        allowed: &["asc", "desc"],
        description: "Sort direction.",
    },
    ParamSpec {
        name: "--next-page",
        kind: ParamKind::String,
        required: false,
        default: None,
        allowed: &[],
        description: "Opaque resume token from a previous page's pagination.next_page.",
    },
    ParamSpec {
        name: "--all",
        kind: ParamKind::Bool,
        required: false,
        default: Some("false"),
        allowed: &[],
        description: "Fetch every page (paced at 1 req/s), bounded by --max-items.",
    },
    ParamSpec {
        name: "--max-items",
        kind: ParamKind::Integer,
        required: false,
        default: Some("500"),
        allowed: &[],
        description: "Safety cap on the number of items --all may accumulate.",
    },
];

#[derive(Args, Debug, Default)]
pub struct PageArgs {
    /// Results per page (Hiver accepts 10-100; API default 10).
    #[arg(long)]
    pub limit: Option<u32>,

    /// Field to sort by (passed through; supported fields depend on the endpoint).
    #[arg(long)]
    pub sort_by: Option<String>,

    /// Sort direction.
    #[arg(long, value_parser = ["asc", "desc"])]
    pub sort_order: Option<String>,

    /// Opaque resume token from a previous page's `pagination.next_page`.
    #[arg(long, conflicts_with = "all")]
    pub next_page: Option<String>,

    /// Fetch every page (paced at 1 req/s), bounded by --max-items.
    #[arg(long)]
    pub all: bool,

    /// Safety cap on the number of items --all may accumulate.
    #[arg(long, default_value_t = 500)]
    pub max_items: usize,
}

impl PageArgs {
    pub fn validate(&self) -> Result<(), CliError> {
        if let Some(l) = self.limit
            && !(10..=100).contains(&l)
        {
            return Err(CliError::user(format!(
                "--limit must be between 10 and 100 (got {l})."
            )));
        }
        Ok(())
    }

    fn query(&self, next_page: Option<&str>) -> Vec<(&'static str, String)> {
        let mut q: Vec<(&'static str, String)> = Vec::new();
        if let Some(l) = self.limit {
            q.push(("limit", l.to_string()));
        }
        if let Some(s) = &self.sort_by {
            q.push(("sort_by", s.clone()));
        }
        if let Some(s) = &self.sort_order {
            q.push(("sort_order", s.clone()));
        }
        if let Some(t) = next_page {
            q.push(("next_page", t.to_string()));
        }
        q
    }
}

/// Fetch one page — or, with `--all`, every page — of a list endpoint.
pub fn fetch_list(
    client: &HiverClient,
    path: &str,
    extra_query: &[(&str, String)],
    page: &PageArgs,
) -> Result<Value, CliError> {
    page.validate()?;
    if !page.all {
        let mut query = page.query(page.next_page.as_deref());
        query.extend(extra_query.iter().map(|(k, v)| (*k, v.clone())));
        return client.get(path, &query);
    }

    // --all: loop on next_page at max page size, respecting the client
    // throttle, until exhaustion or the --max-items cap.
    let mut results: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    let mut truncated = false;
    loop {
        let mut query = page.query(token.as_deref());
        if page.limit.is_none() {
            query.insert(0, ("limit", "100".to_string()));
        }
        query.extend(extra_query.iter().map(|(k, v)| (*k, v.clone())));
        let data = client.get(path, &query)?;
        pages += 1;
        if let Some(items) = data.get("results").and_then(Value::as_array) {
            results.extend(items.iter().cloned());
        }
        token = data
            .get("pagination")
            .and_then(|p| p.get("next_page"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if results.len() >= page.max_items {
            truncated = token.is_some();
            results.truncate(page.max_items);
            break;
        }
        if token.is_none() {
            break;
        }
    }
    Ok(json!({
        "results": results,
        "count": results.len(),
        "pages_fetched": pages,
        "truncated": truncated,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_includes_only_set_fields() {
        let page = PageArgs {
            limit: Some(50),
            sort_order: Some("desc".into()),
            ..Default::default()
        };
        let q = page.query(Some("tok"));
        assert_eq!(
            q,
            vec![
                ("limit", "50".to_string()),
                ("sort_order", "desc".to_string()),
                ("next_page", "tok".to_string()),
            ]
        );
    }

    #[test]
    fn limit_bounds_are_enforced() {
        let low = PageArgs {
            limit: Some(5),
            ..Default::default()
        };
        assert!(low.validate().is_err());
        let high = PageArgs {
            limit: Some(101),
            ..Default::default()
        };
        assert!(high.validate().is_err());
        let ok = PageArgs {
            limit: Some(100),
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
    }
}
