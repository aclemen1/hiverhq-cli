pub mod auth;
pub mod bridge;
pub mod config_cmd;
pub mod conversations;
pub mod drafts;
pub mod ext;
pub mod inboxes;
pub mod mcp;
pub mod meta;
pub mod notes;
pub mod raw;
pub mod schema_cmd;
pub mod skill;
pub mod tags;
pub mod users;

use crate::api::HiverClient;
use crate::config::ResolvedConfig;
use crate::error::CliError;

/// Per-invocation context shared by every command handler: the resolved
/// configuration plus a lazily-built HTTP client (auth/config/skill/meta
/// commands never need one, so we don't require a key up front).
pub struct Ctx {
    pub cfg: ResolvedConfig,
    pub retry_enabled: bool,
}

impl Ctx {
    pub fn client(&self) -> Result<HiverClient, CliError> {
        HiverClient::new(&self.cfg, self.retry_enabled)
    }

    /// Resolved inbox id (flag > HIVER_INBOX_ID > config default_inbox).
    pub fn inbox(&self) -> Result<&str, CliError> {
        self.cfg.require_inbox()
    }
}
