//! Embedded agent skill: `hiver skill show / install`.
//!
//! Ported from rstudio-cli. The skill markdown ships inside the binary
//! (lockstep versioning: `__VERSION__` is substituted with the crate
//! version at render time), and installs into the convention directory
//! of the chosen agent tool.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use serde_json::json;

use crate::VERSION;
use crate::error::CliError;
use crate::output::{Reply, ok_mark, stdout_is_tty};
use crate::schema::{ActionSpec, ErrorSpec, ExampleSpec, ParamKind, ParamSpec};

const SKILL_NAME: &str = "hiver";
const VERSION_PLACEHOLDER: &str = "__VERSION__";
const UPDATE_SECTION_PLACEHOLDER: &str = "__UPDATE_SECTION__";

/// Raw skill template embedded at compile time.
pub const SKILL_TEMPLATE_RAW: &str = include_str!("../skills/hiver.md");

/// MCP-flavored skill, returned in the MCP `initialize` instructions.
pub const MCP_SKILL_RAW: &str = include_str!("../skills/hiver-mcp.md");

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        category: "skill",
        name: "show",
        summary: "Print the embedded hiver skill (markdown, version + install path baked in).",
        description: "The skill is a static markdown file whose frontmatter `version` \
                      tracks the CLI version (they ship together inside the binary). \
                      Accepts the same `--for` and `--target` as `install` so that \
                      `hiver skill show [--for X] [--target Y] > <path>` produces a file \
                      byte-identical to what `install` would have written there.",
        params: &[
            ParamSpec {
                name: "--for",
                kind: ParamKind::Enum,
                required: false,
                default: Some("claude-code"),
                allowed: &["claude-code", "cursor", "cline"],
                description: "Target agent tool whose path/filename is baked into the \
                              self-update section.",
            },
            ParamSpec {
                name: "--target",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Override the auto-resolved directory baked into the \
                              self-update section. `show` never writes.",
            },
        ],
        examples: &[ExampleSpec {
            cmd: "hiver skill show",
            explanation: "Print the skill markdown.",
        }],
        returns: "string (markdown)",
        errors: &[],
        http: None,
        inbox_scoped: false,
    },
    ActionSpec {
        category: "skill",
        name: "install",
        summary: "Install the embedded skill into the current project, for the chosen agent tool.",
        description: "Writes the SKILL.md into a tool-specific location:\n\
                      - `--for claude-code` (default): <root>/.claude/skills/hiver/SKILL.md\n\
                      - `--for cursor`              : <root>/.cursor/rules/hiver.mdc\n\
                      - `--for cline`               : <root>/.clinerules/hiver.md\n\
                      Refuses to overwrite an installed skill whose version is strictly \
                      newer (semver) unless --force.",
        params: &[
            ParamSpec {
                name: "--for",
                kind: ParamKind::Enum,
                required: false,
                default: Some("claude-code"),
                allowed: &["claude-code", "cursor", "cline"],
                description: "Target agent tool. Picks the right directory and filename.",
            },
            ParamSpec {
                name: "--force",
                kind: ParamKind::Bool,
                required: false,
                default: Some("false"),
                allowed: &[],
                description: "Overwrite even if the installed version is newer.",
            },
            ParamSpec {
                name: "--target",
                kind: ParamKind::String,
                required: false,
                default: None,
                allowed: &[],
                description: "Override the auto-resolved directory entirely.",
            },
        ],
        examples: &[
            ExampleSpec {
                cmd: "hiver skill install",
                explanation: "Creates ./.claude/skills/hiver/SKILL.md (Claude Code default).",
            },
            ExampleSpec {
                cmd: "hiver skill install --for cursor",
                explanation: "Creates ./.cursor/rules/hiver.mdc.",
            },
        ],
        returns: "{path, tool, action: 'created'|'updated'|'unchanged', version}",
        errors: &[ErrorSpec {
            kind: "user_error",
            when: "Installed skill is newer and --force was not passed.",
        }],
        http: None,
        inbox_scoped: false,
    },
];

#[derive(Subcommand, Debug)]
pub enum SkillCmd {
    /// Print the embedded skill (markdown), self-update section baked for
    /// the same location `install` would use.
    Show {
        /// Target agent tool (claude-code, cursor, cline).
        #[arg(long = "for", value_parser = ["claude-code", "cursor", "cline"], default_value = "claude-code")]
        target_tool: String,
        /// Override the auto-resolved directory baked into the markdown.
        #[arg(long)]
        target: Option<PathBuf>,
    },
    /// Install the skill in the current project, for the chosen agent tool.
    Install {
        /// Target agent tool (claude-code, cursor, cline).
        #[arg(long = "for", value_parser = ["claude-code", "cursor", "cline"], default_value = "claude-code")]
        target_tool: String,
        /// Overwrite even if the installed version is strictly newer.
        #[arg(long)]
        force: bool,
        /// Override the auto-resolved directory entirely.
        #[arg(long)]
        target: Option<PathBuf>,
    },
}

pub fn run(cmd: &SkillCmd) -> Result<Reply, CliError> {
    match cmd {
        SkillCmd::Show {
            target_tool,
            target,
        } => {
            let (_, _, md) = render_for(target_tool, target.as_deref())?;
            Ok(Reply::Adaptive {
                value: json!(md),
                text: md,
                default_text: true,
            })
        }
        SkillCmd::Install {
            target_tool,
            force,
            target,
        } => install(target_tool, *force, target.as_deref()),
    }
}

/// Render the MCP skill with the version substituted (used by `hiver mcp`
/// for the initialize `instructions` field).
pub fn mcp_instructions() -> String {
    MCP_SKILL_RAW.replace(VERSION_PLACEHOLDER, VERSION)
}

struct InstallLayout {
    tool: &'static str,
    rel_dir: &'static str,
    use_subdir: bool,
    file_name: &'static str,
}

fn layout_for(tool: &str) -> Result<InstallLayout, CliError> {
    match tool {
        "claude-code" => Ok(InstallLayout {
            tool: "claude-code",
            rel_dir: ".claude/skills",
            use_subdir: true,
            file_name: "SKILL.md",
        }),
        "cursor" => Ok(InstallLayout {
            tool: "cursor",
            rel_dir: ".cursor/rules",
            use_subdir: false,
            file_name: "hiver.mdc",
        }),
        "cline" => Ok(InstallLayout {
            tool: "cline",
            rel_dir: ".clinerules",
            use_subdir: false,
            file_name: "hiver.md",
        }),
        other => Err(CliError::user(format!(
            "unknown --for value '{other}'. Expected one of: claude-code, cursor, cline."
        ))),
    }
}

/// Skill markdown rendered for `(tool, target)`. Pure — both `show` and
/// `install` go through this so their outputs agree byte-for-byte.
fn render_for(
    tool: &str,
    target: Option<&Path>,
) -> Result<(InstallLayout, PathBuf, String), CliError> {
    let (layout, target_file) = compute_target_file(tool, target)?;
    let update_cmd = build_update_command(tool, target);
    let section = build_update_section(&target_file, &update_cmd);
    let md = SKILL_TEMPLATE_RAW
        .replace(VERSION_PLACEHOLDER, VERSION)
        .replace(UPDATE_SECTION_PLACEHOLDER, &section);
    Ok((layout, target_file, md))
}

fn compute_target_file(
    tool: &str,
    target: Option<&Path>,
) -> Result<(InstallLayout, PathBuf), CliError> {
    let layout = layout_for(tool)?;
    let base_dir = match target {
        Some(p) => p.to_path_buf(),
        None => find_or_default_dir(layout.rel_dir)?,
    };
    let target_file = if layout.use_subdir {
        base_dir.join(SKILL_NAME).join(layout.file_name)
    } else {
        base_dir.join(layout.file_name)
    };
    Ok((layout, target_file))
}

fn build_update_section(target_file: &Path, update_cmd: &str) -> String {
    format!(
        "This skill is meant to live at:\n\
         \n    {}\n\
         \n\
         To overwrite it with the embedded skill from a newer CLI binary, run the\n\
         exact command below — it has been baked at render time to point at that\n\
         very location:\n\
         \n    {update_cmd}",
        target_file.display(),
    )
}

fn build_update_command(tool: &str, target: Option<&Path>) -> String {
    let mut cmd = String::from("hiver skill install --force");
    if tool != "claude-code" {
        cmd.push_str(&format!(" --for {tool}"));
    }
    if let Some(p) = target {
        cmd.push_str(&format!(
            " --target {}",
            shell_quote(&p.display().to_string())
        ));
    }
    cmd
}

/// Minimal POSIX single-quote escaping for paths embedded in the skill's
/// update command.
fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'/' | b'.' | b'_' | b'-' | b'+' | b'=' | b':' | b',')
        })
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn install(tool: &str, force: bool, target: Option<&Path>) -> Result<Reply, CliError> {
    let (layout, target_file, rendered) = render_for(tool, target)?;

    let action = match fs::read_to_string(&target_file) {
        Ok(existing) => {
            let existing_v = parse_skill_version(&existing).unwrap_or_default();
            let embedded_v = parse_semver(VERSION).unwrap_or_default();
            if existing_v == embedded_v {
                "unchanged"
            } else if existing_v > embedded_v && !force {
                return Err(CliError::user(format!(
                    "skill at {} is newer (v{}) than the embedded one (v{}). \
                     Pass --force to overwrite.",
                    target_file.display(),
                    fmt_semver(&existing_v),
                    VERSION
                )));
            } else {
                "updated"
            }
        }
        Err(_) => "created",
    };

    if action != "unchanged" {
        if let Some(parent) = target_file.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| CliError::internal(format!("create dir {}: {e}", parent.display())))?;
        }
        fs::write(&target_file, rendered)
            .map_err(|e| CliError::internal(format!("write {}: {e}", target_file.display())))?;
    }

    let value = json!({
        "path": target_file.to_string_lossy(),
        "tool": layout.tool,
        "action": action,
        "version": VERSION,
    });
    let mark = ok_mark(stdout_is_tty());
    let text = format!(
        "{mark} {action:<9} {} (v{VERSION}, for {})\n",
        target_file.display(),
        layout.tool,
    );
    Ok(Reply::Adaptive {
        value,
        text,
        default_text: true,
    })
}

/// Find the nearest ancestor of cwd containing `rel_dir`, or default to
/// `<cwd>/<rel_dir>`.
fn find_or_default_dir(rel_dir: &str) -> Result<PathBuf, CliError> {
    let cwd = env::current_dir().map_err(|e| CliError::internal(format!("getcwd: {e}")))?;
    let rel = PathBuf::from(rel_dir);
    let mut probe = cwd.clone();
    loop {
        let candidate = probe.join(&rel);
        if candidate.is_dir() {
            return Ok(candidate);
        }
        if !probe.pop() {
            break;
        }
    }
    Ok(cwd.join(rel))
}

type SemVer = (u32, u32, u32);

fn parse_skill_version(content: &str) -> Option<SemVer> {
    let trimmed = content.trim_start();
    let after_open = trimmed.strip_prefix("---")?;
    let end = after_open.find("\n---")?;
    let frontmatter = &after_open[..end];
    for line in frontmatter.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("version:") {
            return parse_semver(rest.trim());
        }
    }
    None
}

fn parse_semver(s: &str) -> Option<SemVer> {
    let mut parts = s.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn fmt_semver(v: &SemVer) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_template_carries_placeholders() {
        assert!(SKILL_TEMPLATE_RAW.contains(VERSION_PLACEHOLDER));
        assert!(SKILL_TEMPLATE_RAW.contains(UPDATE_SECTION_PLACEHOLDER));
        assert!(MCP_SKILL_RAW.contains(VERSION_PLACEHOLDER));
    }

    #[test]
    fn render_substitutes_version_and_section() {
        let (_, _, md) = render_for("claude-code", Some(Path::new("/tmp/x"))).unwrap();
        assert!(md.contains(&format!("version: {VERSION}")));
        assert!(!md.contains(VERSION_PLACEHOLDER));
        assert!(!md.contains(UPDATE_SECTION_PLACEHOLDER));
    }

    #[test]
    fn render_bakes_target_path_into_section() {
        let (_, file, md) = render_for("claude-code", Some(Path::new("/tmp/my skills"))).unwrap();
        assert!(md.contains("--target '/tmp/my skills'"));
        assert_eq!(file, Path::new("/tmp/my skills/hiver/SKILL.md"));
    }

    #[test]
    fn parses_version_from_frontmatter() {
        let s = "---\nname: foo\nversion: 0.2.5\n---\n# Body\n";
        assert_eq!(parse_skill_version(s), Some((0, 2, 5)));
    }

    #[test]
    fn semver_ordering_is_numeric() {
        assert!(parse_semver("0.10.0").unwrap() > parse_semver("0.2.0").unwrap());
    }

    #[test]
    fn shell_quote_safe_chars() {
        assert_eq!(shell_quote("/usr/local/bin"), "/usr/local/bin");
        assert_eq!(shell_quote("with space"), "'with space'");
    }
}
