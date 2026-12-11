use std::io::{self, Write};
use std::thread;

use crate::config::Repo;
use crate::git::{self, Checked, State, Status};

pub fn run(repos: &[Repo]) -> Vec<Status> {
    thread::scope(|scope| {
        let handles: Vec<_> = repos
            .iter()
            .map(|repo| scope.spawn(|| git::check(repo)))
            .collect();
        handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(status) => status,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    })
}

pub fn render(status: &Status) -> String {
    match &status.state {
        State::Missing => format!("❓ missing  {}", status.alias),
        State::Failed(message) => {
            let message = message.lines().next().unwrap_or_default();
            format!("❗ git error  {}  {message}", status.alias)
        }
        State::Checked(checked) => {
            let notes = note_list(checked);
            let icon = if checked.changes > 0 {
                "🔴"
            } else if notes.is_empty() {
                "🟢"
            } else {
                "🟡"
            };
            let notes = if notes.is_empty() {
                "clean".to_owned()
            } else {
                notes.join(" ")
            };
            format!("{icon}  {:<32} {notes}", status.alias)
        }
    }
}

pub fn print(repos: &[Repo]) {
    let mut view = String::new();
    for status in run(repos) {
        view.push_str(&render(&status));
        view.push('\n');
    }
    // A reader that closes early (`yalla dirty | head -2`) is not a failure.
    let _ = io::stdout().lock().write_all(view.as_bytes());
}

fn note_list(checked: &Checked) -> Vec<String> {
    let mut notes = Vec::new();
    if checked.changes > 0 {
        notes.push(format!("{} uncommitted", checked.changes));
    }
    if checked.ahead > 0 {
        notes.push(format!("{} unpushed", checked.ahead));
    }
    if checked.no_upstream {
        notes.push("no upstream".to_owned());
    }
    for behind in &checked.behind {
        notes.push(format!("{} unpulled ({})", behind.count, behind.remote));
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::render;
    use crate::git::{Behind, Checked, State, Status};

    fn checked(alias: &str, changes: usize, ahead: usize, no_upstream: bool) -> Status {
        Status {
            alias: alias.to_owned(),
            state: State::Checked(Checked {
                branch: Some("main".to_owned()),
                changes,
                ahead,
                no_upstream,
                behind: Vec::new(),
            }),
        }
    }

    fn with_behind(mut status: Status, remote: &str, count: usize) -> Status {
        if let State::Checked(checked) = &mut status.state {
            checked.behind.push(Behind {
                remote: remote.to_owned(),
                count,
            });
        }
        status
    }

    #[test]
    fn clean_repo_is_green_and_says_clean() {
        let status = checked("demo", 0, 0, false);
        assert_eq!(
            render(&status),
            "🟢  demo                             clean"
        );
    }

    #[test]
    fn uncommitted_changes_are_red() {
        let status = checked("demo", 3, 0, false);
        assert_eq!(
            render(&status),
            "🔴  demo                             3 uncommitted"
        );
    }

    #[test]
    fn unpushed_commits_are_yellow() {
        let status = checked("demo", 0, 2, false);
        assert_eq!(
            render(&status),
            "🟡  demo                             2 unpushed"
        );
    }

    #[test]
    fn missing_upstream_is_yellow() {
        let status = checked("demo", 0, 0, true);
        assert_eq!(
            render(&status),
            "🟡  demo                             no upstream"
        );
    }

    #[test]
    fn unpulled_commits_name_the_remote() {
        let status = with_behind(checked("demo", 0, 0, false), "origin", 4);
        assert_eq!(
            render(&status),
            "🟡  demo                             4 unpulled (origin)"
        );
    }

    #[test]
    fn notes_keep_the_script_order() {
        let status = with_behind(checked("demo", 1, 2, false), "overleaf", 3);
        let status = with_behind(status, "origin", 5);
        assert_eq!(
            render(&status),
            "🔴  demo                             1 uncommitted 2 unpushed 3 unpulled (overleaf) 5 unpulled (origin)"
        );
    }

    #[test]
    fn missing_repo_is_question_mark_and_two_spaces() {
        let status = Status {
            alias: "gone".to_owned(),
            state: State::Missing,
        };
        assert_eq!(render(&status), "❓ missing  gone");
    }

    #[test]
    fn git_error_keeps_one_line() {
        let status = Status {
            alias: "demo".to_owned(),
            state: State::Failed("fatal: not a git repository\nhint: more".to_owned()),
        };
        assert_eq!(
            render(&status),
            "❗ git error  demo  fatal: not a git repository"
        );
    }

    #[test]
    fn thirty_one_char_alias_gets_one_space_of_padding() {
        let alias = "0123456789abcdef0123456789abcde";
        assert_eq!(alias.chars().count(), 31);
        let status = checked(alias, 0, 0, false);
        assert_eq!(
            render(&status),
            "🟢  0123456789abcdef0123456789abcde  clean"
        );
    }

    #[test]
    fn thirty_two_char_alias_gets_no_padding() {
        let alias = "0123456789abcdef0123456789abcdef";
        assert_eq!(alias.chars().count(), 32);
        let status = checked(alias, 0, 0, false);
        let line = render(&status);
        assert_eq!(line, "🟢  0123456789abcdef0123456789abcdef clean");
        assert_eq!(line.chars().count(), 41);
    }

    #[test]
    fn alias_longer_than_thirty_two_is_not_truncated() {
        let alias = "0123456789abcdef0123456789abcdefghij";
        assert_eq!(alias.chars().count(), 36);
        let status = checked(alias, 1, 0, false);
        assert_eq!(
            render(&status),
            "🔴  0123456789abcdef0123456789abcdefghij 1 uncommitted"
        );
    }
}
