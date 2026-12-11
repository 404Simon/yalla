use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug)]
pub enum Error {
    /// Discovery found no `yalla.toml` upward and no usable `YALLA_HOME`.
    ConfigNotFound {
        start: PathBuf,
        /// Set when `YALLA_HOME` was set and non-empty.
        yalla_home: Option<PathBuf>,
    },
    CurrentDir {
        source: io::Error,
    },
    ConfigRead {
        path: PathBuf,
        source: io::Error,
    },
    ConfigParse {
        path: PathBuf,
        source: toml::de::Error,
    },
    ConfigInvalid {
        path: PathBuf,
        reason: String,
    },
    UnknownAlias {
        alias: String,
        config: PathBuf,
    },
    AmbiguousAlias {
        alias: String,
        candidates: Vec<String>,
    },
    RepoMissing {
        alias: String,
        path: PathBuf,
    },
    Usage(String),
}

impl Error {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Usage(_) => 2,
            _ => 1,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConfigNotFound { start, yalla_home } => match yalla_home {
                Some(home) => write!(
                    f,
                    "no yalla.toml in `{}` or any parent directory, and `{}` has no config that \
                     contains it",
                    start.display(),
                    home.display()
                ),
                None => write!(
                    f,
                    "no yalla.toml in `{}` or any parent directory; create one there or set \
                     YALLA_HOME",
                    start.display()
                ),
            },
            Self::CurrentDir { source } => {
                write!(f, "cannot determine the current directory: {source}")
            }
            Self::ConfigRead { path, source } => {
                write!(f, "cannot read `{}`: {source}", path.display())
            }
            Self::ConfigParse { path, source } => {
                write!(f, "cannot parse `{}`: {source}", path.display())
            }
            Self::ConfigInvalid { path, reason } => {
                write!(f, "invalid config `{}`: {reason}", path.display())
            }
            Self::UnknownAlias { alias, config } => write!(
                f,
                "unknown alias `{alias}`, no such alias in `{}`",
                config.display()
            ),
            Self::AmbiguousAlias { alias, candidates } => write!(
                f,
                "alias `{alias}` is ambiguous, it matches\n\n{}",
                candidates
                    .iter()
                    .map(|candidate| format!("- `{candidate}`"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            Self::RepoMissing { alias, path } => write!(
                f,
                "alias `{alias}` points to `{}`, which is not a directory",
                path.display()
            ),
            Self::Usage(message) => write!(f, "{message}\n\ntry `yalla help`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn usage_errors_exit_with_two() {
        assert_eq!(Error::Usage("bad".to_owned()).exit_code(), 2);
    }

    #[test]
    fn other_errors_exit_with_one() {
        assert_eq!(
            Error::UnknownAlias {
                alias: "nope".to_owned(),
                config: "yalla.toml".into(),
            }
            .exit_code(),
            1
        );
    }

    #[test]
    fn ambiguous_alias_names_candidates_and_exits_with_one() {
        let error = Error::AmbiguousAlias {
            alias: "e".to_owned(),
            candidates: vec!["evidence".to_owned(), "export".to_owned()],
        };

        assert_eq!(error.exit_code(), 1);
        assert_eq!(
            error.to_string(),
            "alias `e` is ambiguous, it matches\n\n- `evidence`\n- `export`"
        );
    }
}
