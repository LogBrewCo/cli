//! Standalone hosted MCP client configuration (`logbrew mcp install`).
//!
//! Shares canonical client metadata, safe JSON/TOML merging, unified diff rendering,
//! symlink rejection, and checked atomic writes with `logbrew setup --mcp`.

use crate::{CliEnvironment, RuntimeError};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Canonical hosted LogBrew MCP server URL.
pub(crate) const HOSTED_MCP_URL: &str = "https://logbrew.co/mcp";
/// Largest config file `mcp install` or `setup` reads or edits (1 MiB).
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Maximum interactive prompt answer bytes read from stdin.
const MAX_PROMPT_BYTES: u64 = 1024;

/// Supported AI coding clients for `logbrew mcp install`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpInstallClient {
    /// Claude Code project config (`.mcp.json`).
    ClaudeCode,
    /// Cursor project config (`.cursor/mcp.json`).
    Cursor,
    /// Visual Studio Code project config (`.vscode/mcp.json`).
    VsCode,
    /// Codex project config (`.codex/config.toml`).
    Codex,
    /// OpenCode project config (`opencode.json`).
    OpenCode,
}

impl McpInstallClient {
    /// Every supported client in stable output order.
    pub const ALL: [Self; 5] = [
        Self::ClaudeCode,
        Self::Cursor,
        Self::VsCode,
        Self::Codex,
        Self::OpenCode,
    ];

    /// Parses a `--client` argument value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Some(Self::ClaudeCode),
            "cursor" => Some(Self::Cursor),
            "vscode" | "vs-code" => Some(Self::VsCode),
            "codex" => Some(Self::Codex),
            "opencode" => Some(Self::OpenCode),
            _ => None,
        }
    }

    /// Canonical CLI identifier for this client.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Cursor => "cursor",
            Self::VsCode => "vscode",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
        }
    }

    /// Human-readable display name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Cursor => "Cursor",
            Self::VsCode => "VS Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
        }
    }

    /// Project-scoped config file path relative to the working directory.
    #[must_use]
    pub const fn config_path(self) -> &'static str {
        match self {
            Self::ClaudeCode => ".mcp.json",
            Self::Cursor => ".cursor/mcp.json",
            Self::VsCode => ".vscode/mcp.json",
            Self::Codex => ".codex/config.toml",
            Self::OpenCode => "opencode.json",
        }
    }

    /// Project or home directory markers that show this client is in use.
    const fn markers(self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode => &[".claude", "CLAUDE.md", ".mcp.json"],
            Self::Cursor => &[".cursor"],
            Self::VsCode => &[".vscode"],
            Self::Codex => &[".codex"],
            Self::OpenCode => &["opencode.json", ".opencode", ".config/opencode"],
        }
    }

    /// Config format specification for this client.
    const fn format(self) -> ConfigFormat {
        match self {
            Self::ClaudeCode => ConfigFormat::Json {
                key: "mcpServers",
                entry: r#"{ "type": "http", "url": "https://logbrew.co/mcp" }"#,
            },
            Self::Cursor => ConfigFormat::Json {
                key: "mcpServers",
                entry: r#"{ "url": "https://logbrew.co/mcp" }"#,
            },
            Self::VsCode => ConfigFormat::Json {
                key: "servers",
                entry: r#"{ "type": "http", "url": "https://logbrew.co/mcp" }"#,
            },
            Self::Codex => ConfigFormat::CodexToml,
            Self::OpenCode => ConfigFormat::Json {
                key: "mcp",
                entry: r#"{ "type": "remote", "url": "https://logbrew.co/mcp" }"#,
            },
        }
    }
}

/// Options for `logbrew mcp install`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpInstallOptions {
    /// Explicit clients to configure; empty auto-detects from the current and home directories.
    pub clients: Vec<McpInstallClient>,
    /// Preview planned changes without writing files.
    pub dry_run: bool,
    /// Apply changes without prompting in an interactive terminal.
    pub yes: bool,
}

/// Config format for one MCP client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigFormat {
    /// JSON object holding a server map under `key`.
    Json {
        /// Top-level key holding the server map.
        key: &'static str,
        /// JSON object snippet for the `logbrew` server entry.
        entry: &'static str,
    },
    /// Codex TOML config with `[mcp_servers.logbrew]`.
    CodexToml,
}

/// Planned outcome for one client's config file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum McpPlanOutcome {
    /// The `logbrew` MCP server entry is already configured.
    Present,
    /// Safe non-destructive create or update.
    Edit {
        /// Existing file text, or `None` when creating the file.
        before: Option<String>,
        /// Complete file text after the change.
        after: String,
    },
    /// Existing config is malformed, symlinked, oversized, or uses an unsupported layout.
    Manual(String),
}

/// One client paired with its planned config outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct McpClientPlan {
    /// Target client.
    pub(crate) client: McpInstallClient,
    /// Planned config change or no-op.
    pub(crate) outcome: McpPlanOutcome,
}

/// Failure category for checked atomic file writes.
#[derive(Debug)]
pub(crate) enum CheckedWriteError {
    /// Target path or one of its parents is a symlink.
    Symlink,
    /// File contents changed between planning and writing.
    Changed,
    /// Underlying filesystem error.
    Io(std::io::Error),
}

/// Reads one small regular file relative to `dir` without following a symlink.
pub(crate) fn read_regular_file(dir: &Path, relative: &str) -> Option<String> {
    let path = dir.join(relative);
    let metadata = std::fs::symlink_metadata(path.as_path()).ok()?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Joins a relative path under `dir`, returning `None` if any path component is a symlink.
pub(crate) fn check_no_symlinks(dir: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = dir.to_path_buf();
    for component in Path::new(relative).components() {
        path.push(component);
        if std::fs::symlink_metadata(path.as_path())
            .is_ok_and(|metadata| metadata.file_type().is_symlink())
        {
            return None;
        }
    }
    Some(path)
}

/// Atomically writes `contents` to `dir/relative` if it still matches `expected_before`
/// and contains no symlinked components.
pub(crate) fn write_atomic_checked(
    dir: &Path,
    relative: &str,
    expected_before: Option<&str>,
    contents: &str,
    private_mode: bool,
) -> Result<(), CheckedWriteError> {
    let path = check_no_symlinks(dir, relative).ok_or(CheckedWriteError::Symlink)?;
    let current = read_regular_file(dir, relative);
    if current.as_deref() != expected_before
        || (expected_before.is_none() && std::fs::symlink_metadata(path.as_path()).is_ok())
    {
        return Err(CheckedWriteError::Changed);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(CheckedWriteError::Io)?;
    }
    let mut file =
        atomic_write_file::AtomicWriteFile::open(path.as_path()).map_err(CheckedWriteError::Io)?;
    #[cfg(unix)]
    if private_mode && expected_before.is_none() {
        use std::os::unix::fs::PermissionsExt as _;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(CheckedWriteError::Io)?;
    }
    #[cfg(not(unix))]
    let _ = private_mode;
    file.write_all(contents.as_bytes())
        .map_err(CheckedWriteError::Io)?;
    file.commit().map_err(CheckedWriteError::Io)?;
    Ok(())
}

/// Renders a unified-style diff for one planned file change.
pub(crate) fn unified_diff(
    path: &str,
    before_text: Option<&str>,
    after_text: &str,
    context: usize,
) -> String {
    let before = before_text.unwrap_or_default().lines().collect::<Vec<_>>();
    let after = after_text.lines().collect::<Vec<_>>();
    let prefix = before
        .iter()
        .zip(&after)
        .take_while(|(left, right)| left == right)
        .count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let mut text = format!(
        "--- {}\n+++ b/{path}\n",
        if before_text.is_some() {
            format!("a/{path}")
        } else {
            String::from("/dev/null")
        }
    );
    let push_lines = |output: &mut String, mark: char, slice: &[&str]| {
        for line in slice {
            output.push(mark);
            output.push_str(line);
            output.push('\n');
        }
    };
    push_lines(
        &mut text,
        ' ',
        &before[prefix.saturating_sub(context)..prefix],
    );
    push_lines(&mut text, '-', &before[prefix..before.len() - suffix]);
    push_lines(&mut text, '+', &after[prefix..after.len() - suffix]);
    let end = before.len() - suffix;
    push_lines(
        &mut text,
        ' ',
        &before[end..before.len().min(end + context)],
    );
    text
}

/// Detects supported MCP clients from `dir` and `home` and plans each config change.
pub(crate) fn plan_detected(dir: &Path, home: Option<&Path>) -> Vec<McpClientPlan> {
    McpInstallClient::ALL
        .into_iter()
        .filter(|client| {
            client.markers().iter().any(|marker| {
                std::iter::once(dir)
                    .chain(home)
                    .any(|root| std::fs::symlink_metadata(root.join(marker)).is_ok())
            })
        })
        .map(|client| plan_one(dir, client))
        .collect()
}

/// Plans config updates for explicit clients, or auto-detected clients when `explicit` is empty.
fn plan_clients(
    dir: &Path,
    home: Option<&Path>,
    explicit: &[McpInstallClient],
) -> Vec<McpClientPlan> {
    if explicit.is_empty() {
        plan_detected(dir, home)
    } else {
        explicit
            .iter()
            .copied()
            .map(|client| plan_one(dir, client))
            .collect()
    }
}

/// Plans the config file update for one client.
fn plan_one(dir: &Path, client: McpInstallClient) -> McpClientPlan {
    let outcome = match client.format() {
        ConfigFormat::Json { key, entry } => plan_json(dir, client.config_path(), key, entry),
        ConfigFormat::CodexToml => plan_codex_toml(dir, client.config_path()),
    };
    McpClientPlan { client, outcome }
}

/// Plans a non-destructive JSON config create or merge.
fn plan_json(dir: &Path, path: &str, key: &str, entry: &str) -> McpPlanOutcome {
    let manual = || {
        McpPlanOutcome::Manual(format!(
            "Add \"logbrew\": {entry} under \"{key}\" in {path}."
        ))
    };
    let Some(before) = read_regular_file(dir, path) else {
        if std::fs::symlink_metadata(dir.join(path)).is_ok() {
            return manual();
        }
        return McpPlanOutcome::Edit {
            before: None,
            after: format!("{{\n  \"{key}\": {{\n    \"logbrew\": {entry}\n  }}\n}}\n"),
        };
    };
    match merge_json(before.as_str(), key, entry) {
        MergeResult::Present => McpPlanOutcome::Present,
        MergeResult::Updated(after) => McpPlanOutcome::Edit {
            before: Some(before),
            after,
        },
        MergeResult::Unsupported => manual(),
    }
}

/// Plans a non-destructive Codex TOML config create or merge.
fn plan_codex_toml(dir: &Path, path: &str) -> McpPlanOutcome {
    let manual = || {
        McpPlanOutcome::Manual(format!(
            "Add [mcp_servers.logbrew] with url = \"{HOSTED_MCP_URL}\" to {path}."
        ))
    };
    let Some(before) = read_regular_file(dir, path) else {
        if std::fs::symlink_metadata(dir.join(path)).is_ok() {
            return manual();
        }
        return McpPlanOutcome::Edit {
            before: None,
            after: format!("[mcp_servers.logbrew]\nurl = \"{HOSTED_MCP_URL}\"\n"),
        };
    };
    match inspect_codex_toml(before.as_str()) {
        TomlState::Present => McpPlanOutcome::Present,
        TomlState::Missing => {
            let after = append_codex_toml(before.as_str());
            if inspect_codex_toml(after.as_str()) == TomlState::Present {
                McpPlanOutcome::Edit {
                    before: Some(before),
                    after,
                }
            } else {
                manual()
            }
        }
        TomlState::Unsupported => manual(),
    }
}

/// Outcome of merging the hosted MCP server into an existing config file.
enum MergeResult {
    /// Entry already exists.
    Present,
    /// Updated file contents.
    Updated(String),
    /// Existing file is malformed or uses an unsupported layout.
    Unsupported,
}

/// Safely merges `"logbrew": <entry>` into `before` under top-level `key`, preserving all
/// existing keys and other MCP servers.
fn merge_json(before: &str, key: &str, entry: &str) -> MergeResult {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(before) else {
        return MergeResult::Unsupported;
    };
    let Some(root) = value.as_object() else {
        return MergeResult::Unsupported;
    };
    let Ok(entry_value) = serde_json::from_str::<serde_json::Value>(entry) else {
        return MergeResult::Unsupported;
    };

    if let Some(existing_map) = root.get(key) {
        let Some(servers) = existing_map.as_object() else {
            return MergeResult::Unsupported;
        };
        if servers.contains_key("logbrew") {
            return MergeResult::Present;
        }
        let mut expected = value.clone();
        let Some(servers_mut) = expected
            .get_mut(key)
            .and_then(serde_json::Value::as_object_mut)
        else {
            return MergeResult::Unsupported;
        };
        drop(servers_mut.insert(String::from("logbrew"), entry_value));

        let quoted = format!("\"{key}\"");
        let surgical = before
            .find(quoted.as_str())
            .and_then(|start| before[start..].find('{').map(|offset| start + offset + 1))
            .map(|open| {
                let separator = if servers.is_empty() { "" } else { "," };
                format!(
                    "{}\n    \"logbrew\": {entry}{separator}{}",
                    &before[..open],
                    &before[open..]
                )
            });
        return finalize_json_merge(surgical, &expected);
    }

    if root.is_empty() {
        return MergeResult::Updated(format!(
            "{{\n  \"{key}\": {{\n    \"logbrew\": {entry}\n  }}\n}}\n"
        ));
    }

    let mut expected = value.clone();
    let mut servers_map = serde_json::Map::new();
    drop(servers_map.insert(String::from("logbrew"), entry_value));
    let Some(root_mut) = expected.as_object_mut() else {
        return MergeResult::Unsupported;
    };
    drop(root_mut.insert(key.to_owned(), serde_json::Value::Object(servers_map)));

    let surgical = before.find('{').map(|open| {
        format!(
            "{}\n  \"{key}\": {{\n    \"logbrew\": {entry}\n  }},{}",
            &before[..=open],
            &before[open + 1..]
        )
    });
    finalize_json_merge(surgical, &expected)
}

/// Accepts a surgical text edit only when it parses identically to `expected`; otherwise emits
/// pretty-printed `expected`.
fn finalize_json_merge(surgical: Option<String>, expected: &serde_json::Value) -> MergeResult {
    if let Some(candidate) = surgical
        && serde_json::from_str::<serde_json::Value>(candidate.as_str())
            .is_ok_and(|parsed| &parsed == expected)
    {
        return MergeResult::Updated(candidate);
    }
    serde_json::to_string_pretty(expected).map_or(MergeResult::Unsupported, |pretty| {
        MergeResult::Updated(format!("{pretty}\n"))
    })
}

/// Structural classification of an existing Codex `config.toml` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TomlState {
    /// Valid TOML without `mcp_servers.logbrew` and safe to append to.
    Missing,
    /// `mcp_servers.logbrew` is already configured.
    Present,
    /// Malformed TOML or an inline `mcp_servers = { ... }` table that cannot be extended.
    Unsupported,
}

/// Multiline and delimiter tracking state across TOML lines.
#[derive(Default)]
struct TomlScanState {
    /// Inside a `"""..."""` basic multiline string.
    in_multiline_basic: bool,
    /// Inside a `'''...'''` literal multiline string.
    in_multiline_literal: bool,
    /// Open `[` depth for multiline arrays.
    bracket_depth: usize,
    /// Open `{` depth for inline tables.
    brace_depth: usize,
}

/// Inspects a Codex `config.toml` file for existing `mcp_servers.logbrew` entries or syntax errors.
fn inspect_codex_toml(text: &str) -> TomlState {
    if text.as_bytes().contains(&0) {
        return TomlState::Unsupported;
    }
    let mut state = TomlScanState::default();
    let mut section: Vec<String> = Vec::new();
    let mut found_logbrew = false;

    for raw_line in text.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if state.in_multiline_basic
            || state.in_multiline_literal
            || state.bracket_depth > 0
            || state.brace_depth > 0
        {
            if scan_toml_value(line, &mut state).is_err() {
                return TomlState::Unsupported;
            }
            continue;
        }

        let Some(code) = strip_toml_line_comment(line) else {
            return TomlState::Unsupported;
        };
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("[[") {
            let Some(inner) = rest.strip_suffix("]]") else {
                return TomlState::Unsupported;
            };
            let Some(path) = parse_toml_key_path(inner) else {
                return TomlState::Unsupported;
            };
            if is_logbrew_mcp_path(&path) {
                found_logbrew = true;
            }
            section = path;
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix('[') {
            let Some(inner) = rest.strip_suffix(']') else {
                return TomlState::Unsupported;
            };
            let Some(path) = parse_toml_key_path(inner) else {
                return TomlState::Unsupported;
            };
            if is_logbrew_mcp_path(&path) {
                found_logbrew = true;
            }
            section = path;
            continue;
        }

        let Some((lhs, rhs)) = split_toml_assignment(line) else {
            return TomlState::Unsupported;
        };
        let Some(key_parts) = parse_toml_key_path(lhs) else {
            return TomlState::Unsupported;
        };
        let mut full_path = section.clone();
        full_path.extend(key_parts);

        if is_logbrew_mcp_path(&full_path) {
            found_logbrew = true;
        } else if full_path.len() == 1 && full_path[0] == "mcp_servers" {
            let rhs_trimmed = rhs.trim_start();
            if rhs_trimmed.starts_with('{') && inline_table_has_logbrew(rhs_trimmed) {
                found_logbrew = true;
            } else {
                return TomlState::Unsupported;
            }
        }

        if scan_toml_value(rhs, &mut state).is_err() {
            return TomlState::Unsupported;
        }
    }

    if state.in_multiline_basic
        || state.in_multiline_literal
        || state.bracket_depth > 0
        || state.brace_depth > 0
    {
        return TomlState::Unsupported;
    }

    if found_logbrew {
        TomlState::Present
    } else {
        TomlState::Missing
    }
}

/// Returns whether a TOML key path targets `mcp_servers.logbrew` or a subtable/key under it.
fn is_logbrew_mcp_path(path: &[String]) -> bool {
    path.len() >= 2 && path[0] == "mcp_servers" && path[1] == "logbrew"
}

/// Checks whether a single-line TOML inline table `{ ... }` defines a `logbrew` key.
fn inline_table_has_logbrew(rhs: &str) -> bool {
    let Some(rest) = rhs.strip_prefix('{') else {
        return false;
    };
    let Some(close) = rest.rfind('}') else {
        return false;
    };
    let inner = &rest[..close];
    for entry in inner.split(',') {
        if let Some((lhs, _)) = split_toml_assignment(entry)
            && parse_toml_key_path(lhs)
                .is_some_and(|parts| parts.first().map(String::as_str) == Some("logbrew"))
        {
            return true;
        }
    }
    false
}

/// Skips a single-line TOML string starting at `index` (`"` or `'`), returning the next index.
fn skip_toml_single_line_string(bytes: &[u8], mut index: usize) -> Option<usize> {
    let quote = *bytes.get(index)?;
    index += 1;
    while index < bytes.len() {
        if quote == b'"' && bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == quote {
            return Some(index + 1);
        }
        index += 1;
    }
    None
}

/// Scans `line` outside quotes, stopping at `#` or `stop_at`.
/// Returns `Ok(Some(idx))` if `stop_at` was found, `Ok(None)` at `#`/EOL, or `Err(())` on unclosed quotes.
fn find_toml_unquoted(line: &str, stop_at: Option<u8>) -> Result<Option<usize>, ()> {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => index = skip_toml_single_line_string(bytes, index).ok_or(())?,
            b'#' => return Ok(None),
            byte if stop_at == Some(byte) => return Ok(Some(index)),
            _ => index += 1,
        }
    }
    Ok(None)
}

/// Splits `key = value` on the first `=` outside quoted key segments.
fn split_toml_assignment(line: &str) -> Option<(&str, &str)> {
    let index = find_toml_unquoted(line, Some(b'=')).ok().flatten()?;
    Some((&line[..index], &line[index + 1..]))
}

/// Strips a trailing `#` comment from a header or blank line outside quoted strings.
fn strip_toml_line_comment(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => index = skip_toml_single_line_string(bytes, index)?,
            b'#' => return Some(&line[..index]),
            _ => index += 1,
        }
    }
    Some(line)
}

/// Parses a dotted TOML key path (`a.b`, `a."b"`, `a.'b'`).
fn parse_toml_key_path(raw: &str) -> Option<Vec<String>> {
    let bytes = raw.as_bytes();
    let mut index = 0;
    let mut parts = Vec::new();
    loop {
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        let byte = *bytes.get(index)?;
        let segment = match byte {
            b'"' | b'\'' => {
                let end = skip_toml_single_line_string(bytes, index)?;
                let inner = &raw[index + 1..end - 1];
                index = end;
                if byte == b'"' {
                    inner.replace("\\\"", "\"").replace("\\\\", "\\")
                } else {
                    inner.to_owned()
                }
            }
            _ => {
                let start = index;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'_' | b'-'))
                {
                    index += 1;
                }
                if index == start {
                    return None;
                }
                raw[start..index].to_owned()
            }
        };
        parts.push(segment);
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] != b'.' {
            return None;
        }
        index += 1;
    }
    (!parts.is_empty()).then_some(parts)
}

/// Scans a TOML value line segment and updates multiline string and delimiter state.
fn scan_toml_value(text: &str, state: &mut TomlScanState) -> Result<(), ()> {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if state.in_multiline_basic {
            if bytes[index] == b'\\' {
                index += 2;
            } else if bytes[index..].starts_with(b"\"\"\"") {
                state.in_multiline_basic = false;
                index += 3;
            } else {
                index += 1;
            }
            continue;
        }
        if state.in_multiline_literal {
            if bytes[index..].starts_with(b"'''") {
                state.in_multiline_literal = false;
                index += 3;
            } else {
                index += 1;
            }
            continue;
        }
        if bytes[index..].starts_with(b"\"\"\"") {
            state.in_multiline_basic = true;
            index += 3;
        } else if bytes[index..].starts_with(b"'''") {
            state.in_multiline_literal = true;
            index += 3;
        } else {
            match bytes[index] {
                b'#' => break,
                b'"' | b'\'' => index = skip_toml_single_line_string(bytes, index).ok_or(())?,
                b'[' => {
                    state.bracket_depth += 1;
                    index += 1;
                }
                b']' => {
                    state.bracket_depth = state.bracket_depth.checked_sub(1).ok_or(())?;
                    index += 1;
                }
                b'{' => {
                    state.brace_depth += 1;
                    index += 1;
                }
                b'}' => {
                    state.brace_depth = state.brace_depth.checked_sub(1).ok_or(())?;
                    index += 1;
                }
                _ => index += 1,
            }
        }
    }
    Ok(())
}

/// Appends the `[mcp_servers.logbrew]` table to an existing valid Codex TOML config.
fn append_codex_toml(before: &str) -> String {
    let block = format!("[mcp_servers.logbrew]\nurl = \"{HOSTED_MCP_URL}\"\n");
    if before.trim().is_empty() {
        return block;
    }
    if before.ends_with("\n\n") {
        format!("{before}{block}")
    } else if before.ends_with('\n') {
        format!("{before}\n{block}")
    } else {
        format!("{before}\n\n{block}")
    }
}

/// Executes `logbrew mcp install` in non-interactive mode (or `--dry-run` / `--yes` / `--json`).
pub(crate) fn execute<W: Write>(
    env: &CliEnvironment,
    options: &McpInstallOptions,
    json: bool,
    output: &mut W,
) -> Result<(), RuntimeError> {
    run(env, options, json, None::<&mut std::io::Empty>, output)
}

/// Executes `logbrew mcp install` in an interactive terminal, asking before writing files.
pub(crate) fn execute_interactive<R: BufRead, W: Write>(
    env: &CliEnvironment,
    options: &McpInstallOptions,
    input: &mut R,
    output: &mut W,
) -> Result<(), RuntimeError> {
    run(env, options, false, Some(input), output)
}

/// Shared execution body for `logbrew mcp install`.
fn run<R: BufRead, W: Write>(
    env: &CliEnvironment,
    options: &McpInstallOptions,
    json: bool,
    input: Option<&mut R>,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let dir = env.cwd.as_deref().ok_or(RuntimeError::Unavailable {
        message: "current working directory is unavailable",
        next: "run logbrew mcp install from a readable project directory",
    })?;
    let plans = plan_clients(dir, env.home.as_deref(), options.clients.as_slice());
    if plans.is_empty() {
        return write_no_clients(options.dry_run, json, output);
    }

    // Fail closed across all targeted clients before writing any file.
    for plan in &plans {
        if check_no_symlinks(dir, plan.client.config_path()).is_none() {
            return Err(unsafe_file());
        }
        if matches!(plan.outcome, McpPlanOutcome::Manual(_)) {
            return Err(malformed_config());
        }
    }

    let edits = plans
        .iter()
        .filter_map(|plan| match &plan.outcome {
            McpPlanOutcome::Edit { before, after } => {
                Some((plan.client, before.as_deref(), after.as_str()))
            }
            McpPlanOutcome::Present | McpPlanOutcome::Manual(_) => None,
        })
        .collect::<Vec<_>>();

    if options.dry_run {
        return write_report(&plans, &edits, true, json, output);
    }

    if !options.yes
        && !json
        && !edits.is_empty()
        && let Some(input) = input
    {
        writeln!(
            output,
            "LogBrew MCP install\nServer: {HOSTED_MCP_URL}\nChanges:"
        )?;
        for (client, before, after) in &edits {
            writeln!(
                output,
                "{}",
                unified_diff(client.config_path(), *before, after, 2).trim_end()
            )?;
        }
        if !confirm_apply(input, output)? {
            writeln!(output, "No changes made.")?;
            return Ok(());
        }
    }

    for (client, before, after) in &edits {
        write_atomic_checked(dir, client.config_path(), *before, after, false).map_err(
            |error| match error {
                CheckedWriteError::Symlink => unsafe_file(),
                CheckedWriteError::Changed => file_changed(),
                CheckedWriteError::Io(io_error) => RuntimeError::Io(io_error),
            },
        )?;
    }

    write_report(&plans, &edits, false, json, output)
}

/// Prints the empty auto-detection report.
fn write_no_clients<W: Write>(
    dry_run: bool,
    json: bool,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let next = "run logbrew mcp install --client claude|cursor|vscode|codex|opencode";
    if json {
        let body = serde_json::json!({
            "ok": true,
            "server_url": HOSTED_MCP_URL,
            "dry_run": dry_run,
            "status": "no_clients",
            "clients": [],
            "files": [],
            "next": next,
        });
        writeln!(output, "{body}")?;
    } else {
        writeln!(
            output,
            "LogBrew MCP install\nServer: {HOSTED_MCP_URL}\nNo supported MCP clients detected in this directory or home directory.\nNext: {next}"
        )?;
    }
    Ok(())
}

/// Writes the human or JSON report for a completed or dry-run `logbrew mcp install`.
fn write_report<W: Write>(
    plans: &[McpClientPlan],
    edits: &[(McpInstallClient, Option<&str>, &str)],
    dry_run: bool,
    json: bool,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let status = match (dry_run, edits.is_empty()) {
        (_, true) => "present",
        (true, false) => "planned",
        (false, false) => "installed",
    };
    let next = if dry_run && !edits.is_empty() {
        "rerun without --dry-run to write these MCP config files"
    } else {
        "open your AI client to authorize and connect to https://logbrew.co/mcp"
    };

    if json {
        let clients = plans
            .iter()
            .map(|plan| {
                let action = match &plan.outcome {
                    McpPlanOutcome::Present => "present",
                    McpPlanOutcome::Edit { before: None, .. } => "create",
                    McpPlanOutcome::Edit {
                        before: Some(_), ..
                    } => "update",
                    McpPlanOutcome::Manual(_) => "manual",
                };
                serde_json::json!({
                    "id": plan.client.id(),
                    "name": plan.client.display_name(),
                    "config": plan.client.config_path(),
                    "action": action,
                })
            })
            .collect::<Vec<_>>();
        let files = edits
            .iter()
            .map(|(client, before, after)| {
                serde_json::json!({
                    "path": client.config_path(),
                    "action": if before.is_some() { "update" } else { "create" },
                    "diff": unified_diff(client.config_path(), *before, after, 2),
                })
            })
            .collect::<Vec<_>>();
        let body = serde_json::json!({
            "ok": true,
            "server_url": HOSTED_MCP_URL,
            "dry_run": dry_run,
            "status": status,
            "clients": clients,
            "files": files,
            "next": next,
        });
        writeln!(output, "{body}")?;
        return Ok(());
    }

    writeln!(output, "LogBrew MCP install\nServer: {HOSTED_MCP_URL}")?;
    if dry_run {
        writeln!(output, "Mode: dry-run\nNo files changed.")?;
    }
    for plan in plans {
        let label = match (&plan.outcome, dry_run) {
            (McpPlanOutcome::Present, _) => "already configured",
            (McpPlanOutcome::Edit { before: None, .. }, true) => "would create",
            (
                McpPlanOutcome::Edit {
                    before: Some(_), ..
                },
                true,
            ) => "would update",
            (McpPlanOutcome::Edit { before: None, .. }, false) => "created",
            (
                McpPlanOutcome::Edit {
                    before: Some(_), ..
                },
                false,
            ) => "updated",
            (McpPlanOutcome::Manual(_), _) => "manual",
        };
        writeln!(
            output,
            "- {}: {} ({label})",
            plan.client.display_name(),
            plan.client.config_path()
        )?;
    }
    if dry_run && !edits.is_empty() {
        writeln!(output, "Changes:")?;
        for (client, before, after) in edits {
            writeln!(
                output,
                "{}",
                unified_diff(client.config_path(), *before, after, 2).trim_end()
            )?;
        }
    }
    writeln!(output, "Next: {next}")?;
    Ok(())
}

/// Prompts for confirmation before writing MCP config files in an interactive terminal.
fn confirm_apply<R: BufRead, W: Write>(
    input: &mut R,
    output: &mut W,
) -> Result<bool, RuntimeError> {
    write!(output, "Apply these MCP config changes? [Y/n] ")?;
    output.flush()?;
    let mut line = String::new();
    if std::io::Read::take(&mut *input, MAX_PROMPT_BYTES).read_line(&mut line)? == 0 {
        return Ok(false);
    }
    let answer = line.trim().to_ascii_lowercase();
    Ok(answer.is_empty() || answer.starts_with('y'))
}

/// A target path or parent directory is a symlink.
const fn unsafe_file() -> RuntimeError {
    RuntimeError::Unavailable {
        message: "mcp install does not write through symlinks or unreadable files",
        next: "replace the symlink with a regular file, then rerun logbrew mcp install",
    }
}

/// An existing config file is malformed or uses an unsupported layout.
const fn malformed_config() -> RuntimeError {
    RuntimeError::Unavailable {
        message: "an existing MCP config file could not be safely updated",
        next: "fix the malformed config file or add https://logbrew.co/mcp manually, then rerun logbrew mcp install",
    }
}

/// A config file changed on disk between planning and writing.
const fn file_changed() -> RuntimeError {
    RuntimeError::Unavailable {
        message: "an MCP config file changed while mcp install ran",
        next: "rerun logbrew mcp install",
    }
}
