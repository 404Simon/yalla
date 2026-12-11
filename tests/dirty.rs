//! End to end tests for `yalla dirty`.
//!
//! The crate is binary only, so the tests drive the built binary against real
//! temporary git repositories instead of calling `git::check` directly.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_yalla");

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// One root per test, so parallel test threads never share a directory.
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "yalla-dirty-{label}-{}-{unique}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp root");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn config(&self, repos: &[(&str, &str)]) {
        let body: String = std::iter::once("[repos]\n".to_owned())
            .chain(
                repos
                    .iter()
                    .map(|(alias, path)| format!("{alias} = \"{path}\"\n")),
            )
            .collect();
        fs::write(self.path.join("yalla.toml"), body).expect("write config");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_repo(path: &Path) {
    fs::create_dir_all(path).expect("create repo dir");
    git(path, &["init", "-q"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "user.name", "Yalla Test"]);
}

/// A bare remote plus a clone of it with a local user configured.
fn clone_with_origin(temp: &TempDir, name: &str) -> PathBuf {
    let bare = temp.path().join(format!("{name}.git"));
    fs::create_dir_all(&bare).expect("create bare dir");
    git(&bare, &["init", "--bare", "-q"]);
    git(
        temp.path(),
        &["clone", "-q", bare.to_str().expect("utf8 path"), name],
    );
    let clone = temp.path().join(name);
    git(&clone, &["config", "user.email", "test@example.com"]);
    git(&clone, &["config", "user.name", "Yalla Test"]);
    clone
}

fn commit_file(repo: &Path, name: &str, body: &str, message: &str) {
    fs::write(repo.join(name), body).expect("write file");
    git(repo, &["add", "."]);
    git(repo, &["commit", "-qm", message]);
}

fn yalla(root: &Path) -> Output {
    Command::new(BIN)
        .arg("dirty")
        .current_dir(root)
        .env_remove("YALLA_HOME")
        .output()
        .expect("run yalla")
}

/// Dirty and clean repos alike must exit 0.
fn view(output: &Output) -> String {
    assert!(
        output.status.success(),
        "yalla dirty exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn missing_repo_is_missing() {
    let temp = TempDir::new("missing");
    temp.config(&[("gone", "gone/repo")]);
    assert!(!temp.path().join("gone/repo").is_dir());

    assert_eq!(view(&yalla(temp.path())), "❓ missing  gone\n");
}

#[test]
fn plain_directory_is_a_git_error() {
    let temp = TempDir::new("plain");
    fs::create_dir_all(temp.path().join("plain")).expect("create plain dir");
    temp.config(&[("plain", "plain")]);

    let view = view(&yalla(temp.path()));
    assert_eq!(view.lines().count(), 1, "{view}");
    assert!(view.starts_with("❗ git error  plain  "), "{view}");
}

#[test]
fn clean_repo_without_upstream_says_no_upstream() {
    let temp = TempDir::new("clean");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    commit_file(&repo, "a.txt", "one\n", "one");
    temp.config(&[("solo", "repo")]);

    let view = view(&yalla(temp.path()));
    // `no upstream` is a note, so the icon is yellow, as in scripts/dirty.
    assert!(view.starts_with("🟡  solo"), "{view}");
    assert!(view.contains("no upstream"), "{view}");
    assert!(!view.contains("uncommitted"), "{view}");
    assert!(!view.contains("unpushed"), "{view}");
}

#[test]
fn clean_repo_with_upstream_is_green() {
    let temp = TempDir::new("green");
    let clone = clone_with_origin(&temp, "repo");
    commit_file(&clone, "a.txt", "one\n", "one");
    git(&clone, &["push", "-q", "origin", "HEAD"]);
    temp.config(&[("clone", "repo")]);

    let view = view(&yalla(temp.path()));
    assert!(view.starts_with("🟢  clone"), "{view}");
    assert!(view.ends_with("clean\n"), "{view}");
}

#[test]
fn untracked_file_is_uncommitted_and_red() {
    let temp = TempDir::new("untracked");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    commit_file(&repo, "a.txt", "one\n", "one");
    fs::write(repo.join("new.txt"), "two\n").expect("write untracked file");
    temp.config(&[("solo", "repo")]);

    let view = view(&yalla(temp.path()));
    assert!(view.starts_with("🔴  solo"), "{view}");
    assert!(view.contains("1 uncommitted"), "{view}");
}

#[test]
fn commit_after_push_is_one_unpushed() {
    let temp = TempDir::new("ahead");
    let clone = clone_with_origin(&temp, "repo");
    commit_file(&clone, "a.txt", "one\n", "one");
    git(&clone, &["push", "-q", "origin", "HEAD"]);
    commit_file(&clone, "b.txt", "two\n", "two");
    temp.config(&[("clone", "repo")]);

    let view = view(&yalla(temp.path()));
    assert!(view.starts_with("🟡  clone"), "{view}");
    assert!(view.contains("1 unpushed"), "{view}");
}

/// The remote is `origin`, the branch `feature/x`: only the first-slash split
/// finds `origin/feature/x` here.
#[test]
fn branch_with_slash_is_unpulled_from_its_remote() {
    let temp = TempDir::new("behind");
    let clone = clone_with_origin(&temp, "repo");
    git(&clone, &["checkout", "-q", "-b", "feature/x"]);
    commit_file(&clone, "a.txt", "one\n", "one");
    git(&clone, &["push", "-q", "-u", "origin", "feature/x"]);
    commit_file(&clone, "b.txt", "two\n", "two");
    git(&clone, &["push", "-q", "origin", "HEAD"]);
    git(&clone, &["reset", "-q", "--hard", "HEAD~1"]);
    temp.config(&[("repo", "repo")]);

    let view = view(&yalla(temp.path()));
    assert!(view.ends_with("1 unpulled (origin)\n"), "{view}");
}

/// Alias order, not file order and not completion order: the file lists gamma
/// first, and alpha is the only repo with a remote to fetch, so a
/// completion-ordered view would print alpha last.
#[test]
fn view_sorts_repos_by_alias() {
    let temp = TempDir::new("order");
    let alpha = clone_with_origin(&temp, "alpha");
    commit_file(&alpha, "a.txt", "one\n", "one");
    git(&alpha, &["push", "-q", "origin", "HEAD"]);

    let gamma = temp.path().join("gamma");
    init_repo(&gamma);
    commit_file(&gamma, "a.txt", "one\n", "one");
    fs::write(gamma.join("new.txt"), "two\n").expect("write untracked file");

    temp.config(&[("gamma", "gamma"), ("beta", "beta"), ("alpha", "alpha")]);

    let view = view(&yalla(temp.path()));
    let lines: Vec<&str> = view.lines().collect();
    assert_eq!(lines.len(), 3, "{view}");
    assert!(lines[0].starts_with("🟢  alpha"), "{view}");
    assert!(lines[1].starts_with("❓ missing  beta"), "{view}");
    assert!(lines[2].starts_with("🔴  gamma"), "{view}");
}
