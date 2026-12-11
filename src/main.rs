mod cli;
mod config;
mod dirty;
mod error;
mod git;

use std::env;
use std::process::ExitCode;

use cli::Command;
use config::Config;
use error::Error;

fn main() -> ExitCode {
    match args().and_then(|args| run(args.into_iter())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("yalla: {error}");
            ExitCode::from(error.exit_code() as u8)
        }
    }
}

fn args() -> Result<Vec<String>, Error> {
    env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| Error::Usage("arguments must be valid UTF-8".to_owned()))
        })
        .collect()
}

fn run(argv: impl Iterator<Item = String>) -> Result<(), Error> {
    match cli::parse(argv)? {
        Command::Help => println!("{}", cli::help()),
        Command::Version => println!("{}", cli::version()),
        Command::Root => println!("{}", Config::load()?.root().display()),
        Command::Path { alias } => print_path(&alias)?,
        Command::Dirty => {
            let config = Config::load()?;
            dirty::print(&config.repos);
        }
    }
    Ok(())
}

fn print_path(alias: &str) -> Result<(), Error> {
    let config = Config::load()?;
    let repo = config.repo(alias).ok_or_else(|| Error::UnknownAlias {
        alias: alias.to_owned(),
        config: config.file(),
    })?;
    repo.require_dir()?;
    println!("{}", repo.path.display());
    Ok(())
}
