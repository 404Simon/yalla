use crate::error::Error;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Aliases,
    Dirty,
    Path { alias: String },
    Root,
    Help,
    Version,
}

const HELP: &str = "\
yalla - a home repo helper

usage:
  yalla dirty                git overview of all repos
  yalla aliases              list aliases and their repo paths, tab separated
  yalla <alias>              switch to that aliases repo dir (unique prefix is enough, ambiguous prefixes list the matches)
";

pub fn parse(argv: impl Iterator<Item = String>) -> Result<Command, Error> {
    let args: Vec<String> = argv.collect();
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };

    match first.as_str() {
        "aliases" => no_extra_args("aliases", &args, Command::Aliases),
        "dirty" => no_extra_args("dirty", &args, Command::Dirty),
        "path" => match args.as_slice() {
            [_, alias] => Ok(Command::Path {
                alias: alias.clone(),
            }),
            _ => Err(Error::Usage(
                "`yalla path` takes exactly one alias".to_owned(),
            )),
        },
        "root" => no_extra_args("root", &args, Command::Root),
        "help" | "-h" | "--help" => no_extra_args("help", &args, Command::Help),
        "-V" | "--version" => no_extra_args("--version", &args, Command::Version),
        flag if flag.starts_with('-') => Err(Error::Usage(format!("unknown flag `{flag}`"))),
        alias if args.len() == 1 => Ok(Command::Path {
            alias: alias.to_owned(),
        }),
        _ => Err(Error::Usage(format!(
            "expected one alias, got {} arguments",
            args.len()
        ))),
    }
}

fn no_extra_args(name: &str, args: &[String], command: Command) -> Result<Command, Error> {
    match args {
        [_] => Ok(command),
        _ => Err(Error::Usage(format!("`yalla {name}` takes no arguments"))),
    }
}

pub fn help() -> String {
    HELP.to_owned()
}

pub fn version() -> String {
    format!("yalla {}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::{Command, help, parse, version};
    use crate::error::Error;

    fn run(args: &[&str]) -> Result<Command, Error> {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    fn alias(command: Result<Command, Error>) -> String {
        match command {
            Ok(Command::Path { alias }) => alias,
            other => panic!("expected Path, got {other:?}"),
        }
    }

    fn ok(command: Result<Command, Error>) -> Command {
        match command {
            Ok(command) => command,
            Err(error) => panic!("expected Ok, got {error}"),
        }
    }

    fn usage_error(command: Result<Command, Error>) -> String {
        match command {
            Err(Error::Usage(message)) => message,
            other => panic!("expected Usage, got {other:?}"),
        }
    }

    #[test]
    fn no_args_is_help() {
        assert_eq!(ok(run(&[])), Command::Help);
    }

    #[test]
    fn help_spellings_are_help() {
        for arg in ["help", "-h", "--help"] {
            assert_eq!(ok(run(&[arg])), Command::Help, "{arg}");
        }
    }

    #[test]
    fn version_spellings_are_version() {
        for arg in ["-V", "--version"] {
            assert_eq!(ok(run(&[arg])), Command::Version, "{arg}");
        }
        assert_eq!(version(), format!("yalla {}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn help_text_lists_every_documented_command() {
        let help = help();
        for needle in ["dirty", "<alias>"] {
            assert!(help.contains(needle), "help misses `{needle}`");
        }
    }

    #[test]
    fn dirty_is_a_command() {
        assert_eq!(ok(run(&["dirty"])), Command::Dirty);
    }

    #[test]
    fn dirty_is_not_an_alias() {
        assert_eq!(alias(run(&["dirtyish"])), "dirtyish");
        assert_eq!(ok(run(&["dirty"])), Command::Dirty);
    }

    #[test]
    fn aliases_is_a_command() {
        assert_eq!(ok(run(&["aliases"])), Command::Aliases);
        assert_eq!(
            usage_error(run(&["aliases", "extra"])),
            "`yalla aliases` takes no arguments"
        );
    }

    #[test]
    fn root_is_a_command() {
        assert_eq!(ok(run(&["root"])), Command::Root);
    }

    #[test]
    fn path_needs_exactly_one_alias() {
        let expected = "`yalla path` takes exactly one alias";
        assert_eq!(usage_error(run(&["path"])), expected);
        assert_eq!(usage_error(run(&["path", "a", "b"])), expected);
        assert_eq!(alias(run(&["path", "paper"])), "paper");
    }

    #[test]
    fn subcommands_take_no_extra_arguments() {
        assert_eq!(
            usage_error(run(&["dirty", "extra"])),
            "`yalla dirty` takes no arguments"
        );
        assert_eq!(
            usage_error(run(&["root", "extra"])),
            "`yalla root` takes no arguments"
        );
        assert_eq!(
            usage_error(run(&["help", "extra"])),
            "`yalla help` takes no arguments"
        );
        assert_eq!(
            usage_error(run(&["--help", "extra"])),
            "`yalla help` takes no arguments"
        );
        assert_eq!(
            usage_error(run(&["-V", "extra"])),
            "`yalla --version` takes no arguments"
        );
        assert_eq!(
            usage_error(run(&["--version", "extra"])),
            "`yalla --version` takes no arguments"
        );
    }

    #[test]
    fn unknown_flag_is_usage_error() {
        assert_eq!(usage_error(run(&["--bad"])), "unknown flag `--bad`");
        assert_eq!(usage_error(run(&["-x"])), "unknown flag `-x`");
    }

    #[test]
    fn single_word_is_an_alias() {
        assert_eq!(alias(run(&["paper"])), "paper");
        assert_eq!(alias(run(&["dirtyish"])), "dirtyish");
    }

    #[test]
    fn two_words_are_usage_error() {
        assert_eq!(
            usage_error(run(&["paper", "extra"])),
            "expected one alias, got 2 arguments"
        );
    }
}
