# yalla

A home repo helper.

## Install

```
cargo install --path .
```

## Shell integration

`yalla <alias>` cannot change the directory of the calling shell, because a process cannot change its parent. The zsh function does the `cd` itself. Source it from `~/.zshrc`:

```zsh
source ~/dev/yalla-cli/shell/yalla.zsh
```

Adjust the path to where the repo lives.


## Config

`yalla.toml` lists the repos as one `[repos]` table, alias as key and path as value. Paths are relative to the file:

```toml
[repos]
frontend = "../awesome-frontend"
backend = "../awesome-backend"
```

A path may be relative to the `yalla.toml`, absolute, or start with `~`.
An alias must not be empty, duplicate, start with `-`, or be one of `aliases`, `dirty`, `path`, `root`, `help`.

## Commands

| Command         | What it does                                               |
| --------------- | ---------------------------------------------------------- |
| `yalla dirty`   | Git overview over all repos                                |
| `yalla <alias>` | Switch to that aliases repo dir, a unique prefix is enough |
