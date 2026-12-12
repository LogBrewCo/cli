//! Default project UUID resolution from process environment or repository env files.
//!
//! Precedence when `--project` / `--project-id` is omitted:
//! 1. Process environment variables: `LOGBREW_PROJECT_ID` or `LOGBREW_PROJECT`
//! 2. Repository env files from `cwd` up to the Git root (or `cwd` alone outside
//!    a Git repository): `.env.local`, then `.env`, reading `LOGBREW_PROJECT_ID`
//!    or `LOGBREW_PROJECT`.
//!
//! Invalid UUIDs and conflicting `LOGBREW_PROJECT_ID` / `LOGBREW_PROJECT` values
//! within the same scope fail closed without reflecting raw input values.

use crate::ids::is_uuid;
use crate::{CliEnvironment, CliError};
use std::path::{Path, PathBuf};

/// Canonical environment variable for the default project UUID.
pub(crate) const ENV_PROJECT_ID: &str = "LOGBREW_PROJECT_ID";
/// Alias environment variable for the default project UUID.
pub(crate) const ENV_PROJECT: &str = "LOGBREW_PROJECT";
/// Repository env files checked in precedence order inside each directory.
const REPO_ENV_FILES: [&str; 2] = [".env.local", ".env"];
/// Maximum regular env file size inspected for default project resolution.
const MAX_ENV_FILE_BYTES: u64 = 1024 * 1024;
/// Maximum ancestor directories scanned when locating a Git repository root.
const MAX_ANCESTOR_DEPTH: usize = 64;

/// Resolves the default project UUID from process environment or repository env files.
///
/// # Errors
///
/// Returns [`CliError::InvalidDefaultProject`] if the highest-precedence configured
/// source is not a valid UUID, or [`CliError::ConflictingDefaultProject`] if both
/// `LOGBREW_PROJECT_ID` and `LOGBREW_PROJECT` are set to different UUIDs in the same scope.
pub(crate) fn resolve(env: &CliEnvironment) -> Result<Option<String>, CliError> {
    if let Some(project_id) = resolve_process_env(env)? {
        return Ok(Some(project_id));
    }
    let Some(cwd) = env.cwd.as_deref() else {
        return Ok(None);
    };
    resolve_repo_env(cwd)
}

/// Resolves the default project UUID from process environment variables only.
///
/// # Errors
///
/// Returns [`CliError::InvalidDefaultProject`] or [`CliError::ConflictingDefaultProject`]
/// when the process environment values are malformed or contradictory.
pub(crate) fn resolve_process_env(env: &CliEnvironment) -> Result<Option<String>, CliError> {
    resolve_pair(env.project_id.as_deref(), env.project.as_deref())
}

/// Resolves a default project UUID from dotenv file contents.
///
/// # Errors
///
/// Returns [`CliError::InvalidDefaultProject`] or [`CliError::ConflictingDefaultProject`]
/// when `LOGBREW_PROJECT_ID` or `LOGBREW_PROJECT` in `text` is malformed or contradictory.
pub(crate) fn resolve_env_text(text: &str) -> Result<Option<String>, CliError> {
    let mut project_id = None;
    let mut project = None;
    for line in text.lines() {
        let Some((key, value)) = parse_env_assignment(line) else {
            continue;
        };
        if key == ENV_PROJECT_ID {
            project_id = value;
        } else if key == ENV_PROJECT {
            project = value;
        }
    }
    resolve_pair(project_id.as_deref(), project.as_deref())
}

/// Reads the last non-empty assignment for `name` from dotenv text.
pub(crate) fn read_env_var_from_text(text: &str, name: &str) -> Option<String> {
    let mut found = None;
    for line in text.lines() {
        let Some((key, value)) = parse_env_assignment(line) else {
            continue;
        };
        if key == name {
            found = value;
        }
    }
    found
}

/// Walks repository directories from `cwd` up to the Git root (or `cwd` alone).
pub(crate) fn resolve_repo_env(cwd: &Path) -> Result<Option<String>, CliError> {
    let git_root = find_git_root(cwd);
    let mut current = Some(cwd);
    let mut depth = 0_usize;
    while let Some(dir) = current {
        for file in REPO_ENV_FILES {
            if let Some(text) = read_regular_env_file(dir, file)
                && let Some(project_id) = resolve_env_text(text.as_str())?
            {
                return Ok(Some(project_id));
            }
        }
        let at_boundary = git_root.as_deref().is_none_or(|root| dir == root);
        if at_boundary || depth >= MAX_ANCESTOR_DEPTH {
            break;
        }
        current = dir.parent();
        depth = depth.saturating_add(1);
    }
    Ok(None)
}

/// Finds the highest-precedence non-empty value for `name` in `.env.local` or `.env`
/// from `start` up to the Git repository root (or `start` alone outside a Git repo).
pub(crate) fn find_repo_env_var(
    start: &Path,
    name: &str,
) -> Option<(PathBuf, &'static str, String)> {
    let git_root = find_git_root(start);
    let mut current = Some(start);
    let mut depth = 0_usize;
    while let Some(dir) = current {
        for file in REPO_ENV_FILES {
            if let Some(text) = read_regular_env_file(dir, file)
                && let Some(value) = read_env_var_from_text(text.as_str(), name)
            {
                return Some((dir.to_path_buf(), file, value));
            }
        }
        let at_boundary = git_root.as_deref().is_none_or(|root| dir == root);
        if at_boundary || depth >= MAX_ANCESTOR_DEPTH {
            break;
        }
        current = dir.parent();
        depth = depth.saturating_add(1);
    }
    None
}

/// Finds the nearest ancestor directory containing a `.git` directory or worktree file.
fn find_git_root(cwd: &Path) -> Option<PathBuf> {
    let mut current = Some(cwd);
    let mut depth = 0_usize;
    while let Some(dir) = current {
        if std::fs::symlink_metadata(dir.join(".git")).is_ok() {
            return Some(dir.to_path_buf());
        }
        if depth >= MAX_ANCESTOR_DEPTH {
            break;
        }
        current = dir.parent();
        depth = depth.saturating_add(1);
    }
    None
}

/// Reads one bounded regular env file without following symlinks.
fn read_regular_env_file(dir: &Path, name: &str) -> Option<String> {
    let path = dir.join(name);
    let metadata = std::fs::symlink_metadata(path.as_path()).ok()?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_ENV_FILE_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Parses a single `KEY=VALUE` assignment line from a dotenv file.
pub(crate) fn parse_env_assignment(line: &str) -> Option<(&str, Option<String>)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let assignment = trimmed
        .strip_prefix("export")
        .filter(|rest| rest.starts_with(|ch: char| ch.is_ascii_whitespace()))
        .map_or(trimmed, str::trim_start);
    let (key, raw_value) = assignment.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some((key, parse_env_value(raw_value)))
}

/// Extracts one trimmed dotenv value, unwrapping matching quotes and stripping inline comments.
fn parse_env_value(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    let normalized = match value.as_bytes().first().copied() {
        Some(b'"') => unwrap_quoted(&value[1..], '"').unwrap_or(value),
        Some(b'\'') => unwrap_quoted(&value[1..], '\'').unwrap_or(value),
        _ => strip_inline_comment(value),
    };
    let normalized = normalized.trim();
    (!normalized.is_empty()).then(|| normalized.to_owned())
}

/// Unwraps a closing quote when followed only by whitespace or an inline `#` comment.
fn unwrap_quoted(rest: &str, quote: char) -> Option<&str> {
    let (inner, after) = rest.split_once(quote)?;
    let after = after.trim_start();
    (after.is_empty() || after.starts_with('#')).then_some(inner)
}

/// Strips an unquoted `#` comment preceded by whitespace (or leading `#`).
fn strip_inline_comment(value: &str) -> &str {
    if value.starts_with('#') {
        return "";
    }
    let mut previous_was_space = false;
    for (index, ch) in value.char_indices() {
        if ch == '#' && previous_was_space {
            return &value[..index];
        }
        previous_was_space = ch.is_ascii_whitespace();
    }
    value
}

/// Validates and reconciles `LOGBREW_PROJECT_ID` and `LOGBREW_PROJECT` from one scope.
fn resolve_pair(
    project_id: Option<&str>,
    project: Option<&str>,
) -> Result<Option<String>, CliError> {
    let project_id = project_id.map(str::trim).filter(|value| !value.is_empty());
    let project = project.map(str::trim).filter(|value| !value.is_empty());
    match (project_id, project) {
        (None, None) => Ok(None),
        (Some(value), None) | (None, Some(value)) => normalize_uuid(value).map(Some),
        (Some(first), Some(second)) => {
            let first = normalize_uuid(first)?;
            let second = normalize_uuid(second)?;
            if first == second {
                Ok(Some(first))
            } else {
                Err(CliError::ConflictingDefaultProject)
            }
        }
    }
}

/// Validates and lowercases one default project UUID.
fn normalize_uuid(value: &str) -> Result<String, CliError> {
    if is_uuid(value) {
        Ok(value.to_ascii_lowercase())
    } else {
        Err(CliError::InvalidDefaultProject)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// First synthetic project UUID.
    const PROJECT_A: &str = "123e4567-e89b-12d3-a456-426614174000";
    /// Second synthetic project UUID.
    const PROJECT_B: &str = "223e4567-e89b-12d3-a456-426614174000";

    /// Temporary directory removed automatically on drop.
    struct TempDir {
        /// Unique directory path under the OS temp folder.
        path: PathBuf,
    }

    impl TempDir {
        /// Creates a fresh empty directory for one unit test.
        fn new(label: &str) -> Result<Self, std::io::Error> {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "logbrew-default-project-{label}-{}-{nonce}",
                std::process::id()
            ));
            std::fs::create_dir_all(path.as_path())?;
            Ok(Self { path })
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(self.path.as_path()));
        }
    }

    #[test]
    fn dotenv_and_git_boundary_resolution_cover_files_worktrees_and_symlinks()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = TempDir::new("dotenv")?;
        std::fs::write(
            root.path.join(".env"),
            format!("LOGBREW_PROJECT_ID={PROJECT_B}\n"),
        )?;

        let standalone = root.path.join("standalone");
        std::fs::create_dir_all(standalone.as_path())?;
        let standalone_env = CliEnvironment {
            cwd: Some(standalone.clone()),
            ..CliEnvironment::empty()
        };
        assert_eq!(
            resolve(&standalone_env)?,
            None,
            "non-git directory must not inherit parent .env"
        );
        std::fs::write(
            standalone.join(".env"),
            format!("# comment\nexport LOGBREW_PROJECT=\"{PROJECT_A}\" # trailing comment\n"),
        )?;
        assert_eq!(
            resolve(&standalone_env)?,
            Some(PROJECT_A.to_owned()),
            "standalone directory .env must resolve quoted export alias"
        );

        let repo = root.path.join("repo");
        let nested = repo.join("apps/api");
        std::fs::create_dir_all(repo.join(".git"))?;
        std::fs::create_dir_all(nested.as_path())?;
        std::fs::write(nested.join(".env"), "APP_MODE=development\n")?;
        let nested_env = CliEnvironment {
            cwd: Some(nested),
            ..CliEnvironment::empty()
        };
        assert_eq!(
            resolve(&nested_env)?,
            None,
            "git boundary must prevent reading .env above the repository root"
        );
        std::fs::write(
            repo.join(".env"),
            format!("LOGBREW_PROJECT_ID={}\n", PROJECT_A.to_ascii_uppercase()),
        )?;
        assert_eq!(
            resolve(&nested_env)?,
            Some(PROJECT_A.to_owned()),
            "nested subdir must inherit repo root .env and normalize case"
        );
        std::fs::write(
            repo.join(".env.local"),
            format!("LOGBREW_PROJECT='{PROJECT_B}'\n"),
        )?;
        assert_eq!(
            resolve(&nested_env)?,
            Some(PROJECT_B.to_owned()),
            ".env.local must override .env"
        );

        let worktree = root.path.join("wt");
        let wt_sub = worktree.join("sub");
        std::fs::create_dir_all(wt_sub.as_path())?;
        std::fs::write(worktree.join(".git"), "gitdir: ../repo/.git/worktrees/wt\n")?;
        std::fs::write(
            worktree.join(".env"),
            format!("LOGBREW_PROJECT_ID={PROJECT_A}\n"),
        )?;
        assert_eq!(
            resolve(&CliEnvironment {
                cwd: Some(wt_sub),
                ..CliEnvironment::empty()
            })?,
            Some(PROJECT_A.to_owned()),
            "git worktree .git file must act as repository root boundary"
        );

        #[cfg(unix)]
        {
            let linked = root.path.join("linked");
            std::fs::create_dir_all(linked.as_path())?;
            std::os::unix::fs::symlink(root.path.join(".env"), linked.join(".env"))?;
            assert_eq!(
                resolve(&CliEnvironment {
                    cwd: Some(linked),
                    ..CliEnvironment::empty()
                })?,
                None,
                "symlinked .env must be ignored"
            );
        }
        Ok(())
    }

    #[test]
    fn process_env_precedence_and_fail_closed_validation() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = TempDir::new("env")?;
        std::fs::write(
            root.path.join(".env"),
            format!("LOGBREW_PROJECT_ID={PROJECT_B}\n"),
        )?;
        let cwd = Some(root.path.clone());

        let matching = CliEnvironment {
            cwd: cwd.clone(),
            project_id: Some(format!(" {} ", PROJECT_A.to_ascii_uppercase())),
            project: Some(PROJECT_A.to_owned()),
            ..CliEnvironment::empty()
        };
        assert_eq!(
            resolve(&matching)?,
            Some(PROJECT_A.to_owned()),
            "matching process env vars must override repo .env"
        );

        let alias_only = CliEnvironment {
            cwd: cwd.clone(),
            project_id: Some(String::from("   ")),
            project: Some(PROJECT_A.to_owned()),
            ..CliEnvironment::empty()
        };
        assert_eq!(
            resolve(&alias_only)?,
            Some(PROJECT_A.to_owned()),
            "blank LOGBREW_PROJECT_ID must allow LOGBREW_PROJECT"
        );

        assert_eq!(
            resolve(&CliEnvironment {
                cwd: cwd.clone(),
                project: Some(String::from("not-a-uuid")),
                ..CliEnvironment::empty()
            }),
            Err(CliError::InvalidDefaultProject),
            "invalid process env must fail closed instead of falling back to .env"
        );
        assert_eq!(
            resolve(&CliEnvironment {
                cwd: cwd.clone(),
                project_id: Some(PROJECT_A.to_owned()),
                project: Some(PROJECT_B.to_owned()),
                ..CliEnvironment::empty()
            }),
            Err(CliError::ConflictingDefaultProject),
            "conflicting process env vars must fail closed"
        );

        std::fs::write(
            root.path.join(".env.local"),
            format!("LOGBREW_PROJECT_ID={PROJECT_A}\nLOGBREW_PROJECT={PROJECT_B}\n"),
        )?;
        assert_eq!(
            resolve(&CliEnvironment {
                cwd: cwd.clone(),
                ..CliEnvironment::empty()
            }),
            Err(CliError::ConflictingDefaultProject),
            "conflicting keys in one env file must fail closed"
        );

        std::fs::write(
            root.path.join(".env.local"),
            "LOGBREW_PROJECT_ID=\"unclosed\n",
        )?;
        assert_eq!(
            resolve(&CliEnvironment {
                cwd,
                ..CliEnvironment::empty()
            }),
            Err(CliError::InvalidDefaultProject),
            "malformed dotenv value must fail closed"
        );
        Ok(())
    }
}
