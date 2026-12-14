//! End to end tests for the CLI surface.
//!
//! The crate is binary only, so these drive the built binary against temporary
//! config fixtures.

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
        let path =
            env::temp_dir().join(format!("yalla-cli-{label}-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp root");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.path.join(rel);
        fs::create_dir_all(&path).expect("create dir");
        path
    }

    fn config(&self, rel_dir: &str, repos: &[(&str, &str)]) -> PathBuf {
        let body: String = std::iter::once("[repos]\n".to_owned())
            .chain(
                repos
                    .iter()
                    .map(|(alias, path)| format!("{alias} = \"{path}\"\n")),
            )
            .collect();
        let dir = self.dir(rel_dir);
        fs::write(dir.join("yalla.toml"), body).expect("write config");
        dir
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn yalla(dir: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(dir)
        .env_remove("YALLA_HOME")
        .output()
        .expect("run yalla")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("utf-8 stdout")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("utf-8 stderr")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("exit code")
}

/// A project with one existing repo and a nested subdirectory.
fn project() -> TempDir {
    let temp = TempDir::new("project");
    temp.dir("proj/repos/paper");
    temp.dir("proj/sub/deep");
    temp.config("proj", &[("paper", "repos/paper")]);
    temp
}

#[test]
fn bare_yalla_prints_help() {
    let temp = TempDir::new("help");
    let output = yalla(temp.path(), &[]);

    assert_eq!(code(&output), 0);
    let text = stdout(&output);
    for needle in ["usage", "dirty", "<alias>"] {
        assert!(text.contains(needle), "help misses `{needle}`");
    }
}

#[test]
fn help_and_version_flags_exit_zero() {
    let temp = TempDir::new("flags");

    for flag in ["-h", "--help"] {
        let output = yalla(temp.path(), &[flag]);
        assert_eq!(code(&output), 0, "{flag}");
        assert!(stdout(&output).contains("usage"), "{flag}");
    }

    let expected = format!("yalla {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["-V", "--version"] {
        let output = yalla(temp.path(), &[flag]);
        assert_eq!(code(&output), 0, "{flag}");
        assert_eq!(stdout(&output), expected, "{flag}");
    }
}

#[test]
fn path_with_wrong_arity_is_a_usage_error() {
    let temp = TempDir::new("arity");

    for args in [&["path"][..], &["path", "a", "b"][..]] {
        let output = yalla(temp.path(), args);
        assert_eq!(code(&output), 2, "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(stderr(&output).contains("path"), "{args:?}");
    }
}

#[test]
fn unknown_flag_is_a_usage_error() {
    let temp = TempDir::new("bad-flag");
    let output = yalla(temp.path(), &["--bad"]);

    assert_eq!(code(&output), 2);
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("--bad"));
}

#[test]
fn path_and_bare_alias_print_the_same_path() {
    let temp = project();
    let cwd = temp.path().join("proj/sub/deep");

    let by_path = yalla(&cwd, &["path", "paper"]);
    let by_alias = yalla(&cwd, &["paper"]);

    assert_eq!(code(&by_path), 0);
    assert_eq!(code(&by_alias), 0);
    assert_eq!(stdout(&by_path), stdout(&by_alias));
    assert_eq!(
        stdout(&by_path).trim_end(),
        fs::canonicalize(temp.path().join("proj/repos/paper"))
            .expect("canonical repo")
            .to_str()
            .expect("utf-8 path")
    );
}

#[test]
fn aliases_resolve_by_unique_prefix() {
    let temp = TempDir::new("prefix");
    temp.dir("proj/repos/evidence");
    temp.dir("proj/repos/export");
    temp.config(
        "proj",
        &[("evidence", "repos/evidence"), ("export", "repos/export")],
    );
    let cwd = temp.path().join("proj");
    let evidence = fs::canonicalize(temp.path().join("proj/repos/evidence"))
        .expect("canonical repo")
        .to_str()
        .expect("utf-8 path")
        .to_owned();
    let export = fs::canonicalize(temp.path().join("proj/repos/export"))
        .expect("canonical repo")
        .to_str()
        .expect("utf-8 path")
        .to_owned();

    let bare = yalla(&cwd, &["ev"]);
    let by_path = yalla(&cwd, &["path", "ev"]);
    assert_eq!(code(&bare), 0);
    assert_eq!(stdout(&bare).trim_end(), evidence);
    assert_eq!(stdout(&by_path).trim_end(), evidence);

    let ambiguous = yalla(&cwd, &["e"]);
    assert_eq!(code(&ambiguous), 1);
    assert!(ambiguous.stdout.is_empty());
    let text = stderr(&ambiguous);
    assert_eq!(
        text,
        "yalla: alias `e` is ambiguous, it matches\n\n- `evidence`\n- `export`\n"
    );

    let exports = yalla(&cwd, &["ex"]);
    assert_eq!(code(&exports), 0);
    assert_eq!(stdout(&exports).trim_end(), export);

    let by_ambiguous_path = yalla(&cwd, &["path", "e"]);
    assert_eq!(code(&by_ambiguous_path), 1);
    assert!(by_ambiguous_path.stdout.is_empty());
    assert_eq!(stderr(&by_ambiguous_path), text);
}

#[test]
fn single_word_like_empty_alias_is_unknown() {
    let temp = TempDir::new("empty-word");
    temp.dir("repos/only");
    temp.config("", &[("only", "repos/only")]);

    let output = yalla(temp.path(), &[""]);
    assert_eq!(code(&output), 1);
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("unknown alias"), "{output:?}");
}

#[test]
fn unknown_alias_exits_one_and_names_config() {
    let temp = project();
    let output = yalla(&temp.path().join("proj"), &["path", "nope"]);

    assert_eq!(code(&output), 1);
    assert!(output.stdout.is_empty());
    let text = stderr(&output);
    assert!(text.contains("nope"), "{text}");
    assert!(text.contains("yalla.toml"), "{text}");
}

#[test]
fn missing_repo_directory_exits_one() {
    let temp = TempDir::new("missing-repo");
    temp.config("", &[("gone", "gone")]);

    let output = yalla(temp.path(), &["path", "gone"]);
    assert_eq!(code(&output), 1);
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("gone"));
}

#[test]
fn aliases_lists_alias_and_path_per_line() {
    let temp = TempDir::new("aliases");
    temp.dir("one");
    temp.config("", &[("two", "two"), ("one", "one")]);

    let output = yalla(temp.path(), &["aliases"]);
    assert_eq!(code(&output), 0);

    let root = fs::canonicalize(temp.path()).expect("canonical root");
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        [
            format!("one\t{}", root.join("one").display()),
            format!("two\t{}", root.join("two").display()),
        ],
        "{text}"
    );
}

#[test]
fn root_prints_the_config_directory() {
    let temp = project();
    let output = yalla(&temp.path().join("proj/sub/deep"), &["root"]);

    assert_eq!(code(&output), 0);
    assert_eq!(
        stdout(&output).trim_end(),
        fs::canonicalize(temp.path().join("proj"))
            .expect("canonical config dir")
            .to_str()
            .expect("utf-8 path")
    );
}

#[test]
fn dirty_prints_one_line_per_repo() {
    let temp = TempDir::new("dirty");
    temp.config("", &[("two", "two"), ("one", "one")]);

    let output = yalla(temp.path(), &["dirty"]);
    assert_eq!(code(&output), 0);

    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].contains("one"), "{text}");
    assert!(lines[1].contains("two"), "{text}");
}

#[test]
fn empty_yalla_home_is_ignored() {
    let temp = TempDir::new("empty-home");
    let cwd = temp.dir("work/paper/src");
    temp.dir("proj");
    temp.config("proj", &[("paper", "../work/paper")]);
    // Only YALLA_HOME could resolve the config from here: the repo sits outside
    // the project dir, so the upward search finds nothing.

    let output = Command::new(BIN)
        .arg("root")
        .current_dir(&cwd)
        .env("YALLA_HOME", "")
        .output()
        .expect("run yalla");

    assert_eq!(code(&output), 1);
    assert!(output.stdout.is_empty());
    let text = stderr(&output);
    assert!(text.contains("no yalla.toml"), "{text}");
    // The unset branch, not the empty-home branch.
    assert!(!text.contains("``"), "{text}");
    assert!(text.contains("set YALLA_HOME"), "{text}");
}
