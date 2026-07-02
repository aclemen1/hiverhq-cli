pub mod api;
pub mod cli;
pub mod commands;
pub mod config;
pub mod error;
pub mod output;
pub mod pagination;
pub mod schema;

/// Single source of truth for the CLI version. The embedded skill ships
/// inside the binary and carries the same version (lockstep contract).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
