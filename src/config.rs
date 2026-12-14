use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::Error;

pub const CONFIG_FILE: &str = "yalla.toml";
pub const HOME_ENV: &str = "YALLA_HOME";
const RESERVED: [&str; 5] = ["aliases", "dirty", "path", "root", "help"];

#[derive(Debug)]
pub struct Config {
    /// Absolute directory that contains the active `yalla.toml`.
    pub root: PathBuf,
    /// Sorted by alias in byte order. TOML tables are unordered, so the file
    /// order carries no meaning.
    pub repos: Vec<Repo>,
}

#[derive(Debug)]
pub struct Repo {
    pub alias: String,
    /// Absolute, canonical when the directory exists.
    pub path: PathBuf,
}

#[derive(Deserialize)]
struct RawConfig {
    // A BTreeMap sorts keys, which is exactly the order we want downstream.
    #[serde(default)]
    repos: BTreeMap<String, String>,
}

impl Config {
    pub fn load() -> Result<Self, Error> {
        let cwd = env::current_dir().map_err(|source| Error::CurrentDir { source })?;
        Self::load_from(&cwd)
    }

    pub fn load_from(start: &Path) -> Result<Self, Error> {
        let home = env::var_os(HOME_ENV)
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty());
        Self::load_from_with(start, home.as_deref())
    }

    /// Discovery with the environment passed in, so tests can drive it.
    pub fn load_from_with(start: &Path, yalla_home: Option<&Path>) -> Result<Self, Error> {
        if let Some(file) = find_upward(start) {
            return parse_file(&file);
        }
        if let Some(home) = yalla_home {
            let file = home.join(CONFIG_FILE);
            if file.is_file() {
                if within(home, start) {
                    return parse_file(&file);
                }
                // `start` outside the home dir can still be inside one of its repos,
                // but a config error there belongs to another project, so ignore it.
                match parse_file(&file) {
                    Ok(config) if config.contains(start) => return Ok(config),
                    _ => {}
                }
            }
        }
        Err(Error::ConfigNotFound {
            start: start.to_path_buf(),
            yalla_home: yalla_home.map(Path::to_path_buf),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn file(&self) -> PathBuf {
        self.root.join(CONFIG_FILE)
    }

    pub fn repo(&self, alias: &str) -> Option<&Repo> {
        self.repos.iter().find(|repo| repo.alias == alias)
    }

    /// An exact alias wins; otherwise `name` must be a unique alias prefix.
    pub fn resolve(&self, name: &str) -> Result<&Repo, Error> {
        if let Some(repo) = self.repo(name) {
            return Ok(repo);
        }
        let matches: Vec<&Repo> = self
            .repos
            .iter()
            .filter(|repo| !name.is_empty() && repo.alias.starts_with(name))
            .collect();
        match matches.as_slice() {
            [repo] => Ok(repo),
            [] => Err(Error::UnknownAlias {
                alias: name.to_owned(),
                config: self.file(),
            }),
            _ => Err(Error::AmbiguousAlias {
                alias: name.to_owned(),
                candidates: matches.iter().map(|repo| repo.alias.clone()).collect(),
            }),
        }
    }

    /// True when `start` is inside the config root or inside one of its repos.
    fn contains(&self, start: &Path) -> bool {
        within(&self.root, start) || self.repos.iter().any(|repo| within(&repo.path, start))
    }
}

impl Repo {
    pub fn require_dir(&self) -> Result<(), Error> {
        if self.path.is_dir() {
            Ok(())
        } else {
            Err(Error::RepoMissing {
                alias: self.alias.clone(),
                path: self.path.clone(),
            })
        }
    }
}

/// Both sides are canonicalized because a shell can hand over a logical path
/// with symlinks in it.
fn within(root: &Path, start: &Path) -> bool {
    let canonical = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical(start).starts_with(canonical(root))
}

fn find_upward(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(current) = dir {
        let candidate = current.join(CONFIG_FILE);
        if candidate.is_file() {
            return Some(candidate);
        }
        dir = current.parent();
    }
    None
}

fn parse_file(file: &Path) -> Result<Config, Error> {
    let text = fs::read_to_string(file).map_err(|source| Error::ConfigRead {
        path: file.to_path_buf(),
        source,
    })?;
    let raw: RawConfig = toml::from_str(&text).map_err(|source| Error::ConfigParse {
        path: file.to_path_buf(),
        source,
    })?;
    if raw.repos.is_empty() {
        return Err(invalid(file, "no [repos] entry, add at least one"));
    }

    let dir = file.parent().unwrap_or(file);
    let root = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let home = env::var_os("HOME").map(PathBuf::from);
    let mut repos: Vec<Repo> = Vec::with_capacity(raw.repos.len());
    for (raw_alias, raw_path) in raw.repos {
        let alias = raw_alias.trim();
        if alias.is_empty() {
            return Err(invalid(file, "an entry has an empty alias"));
        }
        if RESERVED.contains(&alias) {
            return Err(invalid(
                file,
                format!("alias `{alias}` is reserved ({})", RESERVED.join(", ")),
            ));
        }
        if alias.starts_with('-') {
            return Err(invalid(
                file,
                format!("alias `{alias}` must not start with `-`"),
            ));
        }
        if repos.iter().any(|repo| repo.alias == alias) {
            return Err(invalid(file, format!("duplicate alias `{alias}`")));
        }
        let path = raw_path.trim();
        if path.is_empty() {
            return Err(invalid(file, format!("alias `{alias}` has an empty path")));
        }
        repos.push(Repo {
            alias: alias.to_owned(),
            path: resolve(&root, path, home.as_deref()),
        });
    }
    // Trimming can put a padded key out of the map's byte order (` z` < `a`).
    repos.sort_by(|a, b| a.alias.cmp(&b.alias));
    Ok(Config { root, repos })
}

fn resolve(dir: &Path, raw: &str, home: Option<&Path>) -> PathBuf {
    let path = if raw == "~" || raw.starts_with("~/") {
        // `~user` is not expanded, it stays relative to the config dir.
        let rest = raw
            .strip_prefix('~')
            .unwrap_or_default()
            .trim_start_matches('/');
        match home {
            Some(home) => home.join(rest),
            None => dir.join(raw),
        }
    } else if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        dir.join(raw)
    };
    fs::canonicalize(&path).unwrap_or(path)
}

fn invalid(path: &Path, reason: impl Into<String>) -> Error {
    Error::ConfigInvalid {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                env::temp_dir().join(format!("yalla-test-{label}-{}-{unique}", process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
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

        fn config(&self, rel_dir: &str, body: &str) -> PathBuf {
            let dir = self.dir(rel_dir);
            let file = dir.join(CONFIG_FILE);
            fs::write(&file, body).expect("write config");
            file
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn canonical(path: &Path) -> PathBuf {
        fs::canonicalize(path).expect("canonicalize")
    }

    fn expect_invalid(body: &str) -> String {
        let temp = TempDir::new("invalid");
        temp.config("", body);
        let error = Config::load_from_with(temp.path(), None).expect_err("config must be invalid");
        match error {
            Error::ConfigInvalid { path, reason } => {
                assert_eq!(path, temp.path().join(CONFIG_FILE));
                reason
            }
            other => panic!("expected ConfigInvalid, got {other}"),
        }
    }

    #[test]
    fn relative_path_resolves_against_config_dir() {
        let temp = TempDir::new("relative");
        let repo = temp.dir("repos/paper");
        temp.config("", "[repos]\npaper = \"repos/paper\"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert_eq!(config.root(), canonical(temp.path()));
        assert_eq!(config.repos.len(), 1);
        assert_eq!(config.repos[0].path, canonical(&repo));
        assert!(config.repo("paper").is_some());
    }

    #[test]
    fn absolute_path_is_kept() {
        let temp = TempDir::new("absolute");
        let repo = temp.dir("elsewhere/repo");
        let body = format!("[repos]\nrepo = \"{}\"\n", repo.display());
        temp.config("", &body);

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert_eq!(config.repos[0].path, canonical(&repo));
    }

    #[test]
    fn tilde_path_expands_to_home() {
        let dir = Path::new("/cfg");
        let home = Path::new("/home/tester");

        assert_eq!(
            resolve(dir, "~/repos/paper", Some(home)),
            Path::new("/home/tester/repos/paper")
        );
        assert_eq!(resolve(dir, "~", Some(home)), home);
        assert_eq!(
            resolve(dir, "~/repos/paper", None),
            Path::new("/cfg/~/repos/paper")
        );
        assert_eq!(
            resolve(dir, "~root/foo", Some(home)),
            Path::new("/cfg/~root/foo")
        );
        assert_eq!(resolve(dir, "~root/foo", None), Path::new("/cfg/~root/foo"));
    }

    #[test]
    fn missing_config_is_not_found() {
        let temp = TempDir::new("missing");
        let nested = temp.dir("a/b");

        let error = Config::load_from_with(&nested, None).expect_err("no config");
        assert!(matches!(error, Error::ConfigNotFound { .. }));
    }

    #[test]
    fn empty_repos_is_invalid() {
        let reason = expect_invalid("");
        assert!(reason.contains("no [repos]"), "{reason}");
    }

    #[test]
    fn empty_alias_is_invalid() {
        let reason = expect_invalid("[repos]\n\"\" = \"x\"\n");
        assert!(reason.contains("empty alias"), "{reason}");
    }

    #[test]
    fn empty_path_is_invalid() {
        let reason = expect_invalid("[repos]\nx = \"\"\n");
        assert!(reason.contains("empty path"), "{reason}");
    }

    #[test]
    fn exact_duplicate_key_is_a_parse_error() {
        let temp = TempDir::new("duplicate-key");
        temp.config("", "[repos]\na = \"a\"\na = \"b\"\n");

        let error = Config::load_from_with(temp.path(), None).expect_err("toml rejects it");
        match error {
            Error::ConfigParse { path, source } => {
                assert_eq!(path, temp.path().join(CONFIG_FILE));
                assert!(source.to_string().contains("duplicate"), "{source}");
            }
            other => panic!("expected ConfigParse, got {other}"),
        }
    }

    #[test]
    fn alias_colliding_after_trim_is_invalid() {
        let reason = expect_invalid("[repos]\np = \"a\"\n\" p \" = \"b\"\n");
        assert!(reason.contains("duplicate alias `p`"), "{reason}");
    }

    #[test]
    fn repos_are_sorted_by_alias_after_trimming() {
        let temp = TempDir::new("sorted");
        // `" z"` sorts before `a` in raw byte order, so only a sort after
        // trimming puts it last.
        temp.config("", "[repos]\n\" z\" = \"z\"\na = \"a\"\nm = \"m\"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        let aliases: Vec<&str> = config
            .repos
            .iter()
            .map(|repo| repo.alias.as_str())
            .collect();
        assert_eq!(aliases, ["a", "m", "z"]);
    }

    #[test]
    fn legacy_table_array_is_a_parse_error() {
        let temp = TempDir::new("legacy-format");
        temp.config("", "[[repos]]\nalias = \"paper\"\npath = \"repos/paper\"\n");

        let error = Config::load_from_with(temp.path(), None).expect_err("old format is rejected");
        match error {
            Error::ConfigParse { path, .. } => assert_eq!(path, temp.path().join(CONFIG_FILE)),
            other => panic!("expected ConfigParse, got {other}"),
        }
    }

    #[test]
    fn reserved_alias_is_invalid() {
        for alias in RESERVED {
            let body = format!("[repos]\n{alias} = \"x\"\n");
            let reason = expect_invalid(&body);
            assert!(reason.contains("reserved"), "{reason}");
        }
    }

    #[test]
    fn alias_starting_with_dash_is_invalid() {
        let reason = expect_invalid("[repos]\n\"-x\" = \"x\"\n");
        assert!(reason.contains("`-x`"), "{reason}");
        assert!(reason.contains("must not start with `-`"), "{reason}");
    }

    #[test]
    fn padded_alias_is_trimmed() {
        let temp = TempDir::new("padded-alias");
        temp.dir("repos/one");
        temp.config("", "[repos]\n\" p \" = \"repos/one\"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert_eq!(config.repos[0].alias, "p");
        assert!(config.repo("p").is_some());
    }

    #[test]
    fn padded_path_resolves_like_a_clean_path() {
        let temp = TempDir::new("padded");
        let repo = temp.dir("repos/one");
        temp.config("", "[repos]\none = \"  repos/one  \"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert_eq!(config.repos[0].path, canonical(&repo));
    }

    #[test]
    fn discovery_walks_up_from_subdirectory() {
        let temp = TempDir::new("walk");
        let repo = temp.dir("work/repo");
        temp.config("", "[repos]\nrepo = \"work/repo\"\n");
        let nested = temp.dir("work/repo/src/deep");

        let config = Config::load_from_with(&nested, None).expect("load config");
        assert_eq!(config.root(), canonical(temp.path()));
        assert_eq!(config.repos[0].path, canonical(&repo));
    }

    #[test]
    fn yalla_home_applies_inside_a_repo() {
        let temp = TempDir::new("home-repo");
        let project = temp.dir("proj");
        let repo = temp.dir("work/repo");
        temp.config("proj", "[repos]\nrepo = \"../work/repo\"\n");
        let nested = temp.dir("work/repo/src");

        let config =
            Config::load_from_with(&nested, Some(&project)).expect("resolves via YALLA_HOME");
        assert_eq!(config.root(), canonical(&project));
        assert_eq!(config.repos[0].path, canonical(&repo));
    }

    #[test]
    fn yalla_home_is_ignored_outside_root_and_repos() {
        let temp = TempDir::new("home-outside");
        let project = temp.dir("proj");
        temp.dir("work/repo");
        temp.config("proj", "[repos]\nrepo = \"../work/repo\"\n");
        let elsewhere = temp.dir("elsewhere");

        let error =
            Config::load_from_with(&elsewhere, Some(&project)).expect_err("stale YALLA_HOME");
        assert!(matches!(error, Error::ConfigNotFound { .. }));
    }

    #[test]
    fn nearest_config_beats_yalla_home() {
        let temp = TempDir::new("beats-home");
        let here = temp.dir("here");
        temp.config("here", "[repos]\nlocal = \"sub\"\n");
        let other = temp.dir("other");
        temp.config("other", "[repos]\nother = \"sub\"\n");
        let nested = temp.dir("here/sub/deep");

        let config = Config::load_from_with(&nested, Some(&other)).expect("load config");
        assert_eq!(config.root(), canonical(&here));
        assert!(config.repo("local").is_some());
    }

    #[test]
    fn yalla_home_without_config_is_not_found() {
        let temp = TempDir::new("home-empty");
        let project = temp.dir("proj");
        let cwd = temp.dir("proj/sub");

        let error =
            Config::load_from_with(&cwd, Some(&project)).expect_err("no yalla.toml in YALLA_HOME");
        assert!(matches!(error, Error::ConfigNotFound { .. }));
    }

    #[test]
    fn missing_repo_directory_is_repo_missing() {
        let temp = TempDir::new("repo-missing");
        temp.config("", "[repos]\ngone = \"nope\"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        let error = config.repos[0].require_dir().expect_err("missing dir");
        assert!(matches!(error, Error::RepoMissing { alias, .. } if alias == "gone"));
    }

    #[test]
    fn resolve_prefers_an_exact_alias_over_a_longer_prefix_match() {
        let temp = TempDir::new("resolve-exact");
        temp.dir("repos/ev");
        temp.dir("repos/evidence");
        temp.config(
            "",
            "[repos]\nev = \"repos/ev\"\nevidence = \"repos/evidence\"\n",
        );

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        let repo = config.resolve("ev").expect("exact alias wins");
        assert_eq!(repo.alias, "ev");
    }

    #[test]
    fn resolve_accepts_a_unique_prefix() {
        let temp = TempDir::new("resolve-prefix");
        temp.dir("repos/evidence");
        temp.dir("repos/export");
        temp.config(
            "",
            "[repos]\nevidence = \"repos/evidence\"\nexport = \"repos/export\"\n",
        );

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert_eq!(
            config.resolve("ev").expect("unique prefix").alias,
            "evidence"
        );
        assert_eq!(
            config.resolve("expo").expect("unique prefix").alias,
            "export"
        );
    }

    #[test]
    fn resolve_reports_an_ambiguous_prefix() {
        let temp = TempDir::new("resolve-ambiguous");
        temp.dir("repos/evidence");
        temp.dir("repos/export");
        temp.config(
            "",
            "[repos]\nevidence = \"repos/evidence\"\nexport = \"repos/export\"\n",
        );

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        match config.resolve("e") {
            Err(Error::AmbiguousAlias { alias, candidates }) => {
                assert_eq!(alias, "e");
                assert_eq!(candidates, ["evidence", "export"]);
            }
            other => panic!("expected AmbiguousAlias, got {other:?}"),
        }
    }

    #[test]
    fn resolve_reports_an_unknown_alias() {
        let temp = TempDir::new("resolve-unknown");
        temp.dir("repos/evidence");
        temp.config("", "[repos]\nevidence = \"repos/evidence\"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        match config.resolve("zzz") {
            Err(Error::UnknownAlias {
                alias,
                config: file,
            }) => {
                assert_eq!(alias, "zzz");
                assert_eq!(file, temp.path().join(CONFIG_FILE));
            }
            other => panic!("expected UnknownAlias, got {other:?}"),
        }
    }

    #[test]
    fn resolve_rejects_an_empty_name() {
        let temp = TempDir::new("resolve-empty");
        temp.dir("repos/only");
        temp.config("", "[repos]\nonly = \"repos/only\"\n");

        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert!(matches!(
            config.resolve(""),
            Err(Error::UnknownAlias { .. })
        ));

        temp.config(
            "",
            "[repos]\nevidence = \"repos/only\"\nexport = \"repos/only\"\n",
        );
        let config = Config::load_from_with(temp.path(), None).expect("load config");
        assert!(matches!(
            config.resolve(""),
            Err(Error::UnknownAlias { .. })
        ));
    }

    #[test]
    fn inner_config_beats_outer_config_and_yalla_home() {
        let temp = TempDir::new("inner-wins");
        let start = temp.dir("proj/inner/sub");
        temp.config("proj", "[repos]\nouter = \"outer-repo\"\n");
        temp.config("proj/inner", "[repos]\ninner = \"inner-repo\"\n");
        let yalla_home = temp.path().join("proj");

        let config = Config::load_from_with(&start, Some(&yalla_home)).expect("load config");
        assert_eq!(config.root(), canonical(&temp.path().join("proj/inner")));
        assert!(config.repo("inner").is_some());
    }

    #[test]
    fn broken_foreign_yalla_home_reports_not_found() {
        let temp = TempDir::new("broken-home");
        let project = temp.dir("proj");
        temp.config("proj", "this is not toml");
        let elsewhere = temp.dir("elsewhere");

        let error = Config::load_from_with(&elsewhere, Some(&project)).expect_err("not found");
        assert!(matches!(error, Error::ConfigNotFound { .. }), "{error}");
    }
}
