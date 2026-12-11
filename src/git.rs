use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::config::Repo;

pub struct Status {
    pub alias: String,
    pub state: State,
}

pub enum State {
    Missing,
    Checked(Checked),
    Failed(String),
}

pub struct Checked {
    pub branch: Option<String>,
    /// Lines of `git status --porcelain`.
    pub changes: usize,
    /// Commits on HEAD that the upstream does not have.
    pub ahead: usize,
    pub no_upstream: bool,
    /// One entry per remote branch with commits HEAD does not have.
    pub behind: Vec<Behind>,
}

pub struct Behind {
    pub remote: String,
    pub count: usize,
}

pub fn check(repo: &Repo) -> Status {
    let status = |state| Status {
        alias: repo.alias.clone(),
        state,
    };
    if !repo.path.is_dir() {
        return status(State::Missing);
    }
    let path = repo.path.as_path();

    let branch = lines(path, &["symbolic-ref", "--short", "-q", "HEAD"])
        .ok()
        .and_then(|lines| lines.into_iter().next())
        .filter(|branch| !branch.is_empty());

    fetch(path);

    let changes = match lines(path, &["status", "--porcelain"]) {
        Ok(lines) => lines.iter().filter(|line| !line.is_empty()).count(),
        Err(error) => return status(State::Failed(error.to_string())),
    };

    let upstream = lines(
        path,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .ok()
    .and_then(|lines| lines.into_iter().next())
    .filter(|upstream| !upstream.is_empty());
    let (ahead, no_upstream) = match upstream {
        Some(upstream) => (count(path, &format!("{upstream}..HEAD")), false),
        None => (0, true),
    };

    let mut checked = Checked {
        branch,
        changes,
        ahead,
        no_upstream,
        behind: Vec::new(),
    };
    let refs = lines(
        path,
        &[
            "for-each-ref",
            "--format=%(refname:strip=2)",
            "refs/remotes",
        ],
    )
    .unwrap_or_default();
    if let Some(branch) = checked.branch.as_deref() {
        for reference in refs {
            let Some((remote, name)) = reference.split_once('/') else {
                continue;
            };
            if name != branch {
                continue;
            }
            let count = count(path, &format!("HEAD..{reference}"));
            if count > 0 {
                checked.behind.push(Behind {
                    remote: remote.to_owned(),
                    count,
                });
            }
        }
    }

    status(State::Checked(checked))
}

/// Fetch every remote so commits pushed elsewhere count as unpulled. No prompt,
/// no output, failures ignored. No `--no-optional-locks`: fetch writes refs and
/// FETCH_HEAD, never the index, so there is no optional lock to skip.
fn fetch(path: &Path) {
    let _ = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["fetch", "--all", "--quiet"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Commits in `range`, 0 when git cannot answer.
fn count(path: &Path, range: &str) -> usize {
    lines(path, &["rev-list", "--count", range])
        .ok()
        .and_then(|lines| {
            lines
                .first()
                .and_then(|line| line.trim().parse::<usize>().ok())
        })
        .unwrap_or(0)
}

/// Stdout of `git -C <path> <args>` as lines. A non-zero exit is an error whose
/// message is git's first stderr line. `--no-optional-locks` keeps `status` from
/// rewriting `.git/index`, so the check stays read-only and cannot race a
/// concurrent git.
fn lines(path: &Path, args: &[&str]) -> io::Result<Vec<String>> {
    let output = Command::new("git")
        .args(["--no-optional-locks", "-C"])
        .arg(path)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(failure(&output)));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect())
}

fn failure(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || format!("git exited with {}", output.status),
            str::to_owned,
        )
}
