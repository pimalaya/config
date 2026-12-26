---
cairn: spec
capability: toml
status: current
---

# TOML

The `toml` feature reads a product's TOML configuration through `toml::load`, an io-free coroutine: its default paths, the layering of several files, a missing configuration, a parse error shown by its position, and the account a command runs against.

### Requirement: The crate is I/O-free
The crate SHALL be `no_std` with `alloc`, and SHALL reach the system only through the requests its io-free coroutines yield: `EnvGet` and `EnvHomeGet` (io-env), `FsPathMeta`, `FsPathCanonicalize` and `FsFileRead` (io-fs), `ProcessExec` (io-process) and `NotifySend` (io-notify). `std` SHALL come in only with the `net` feature, for the paths of its tables, which `net-std` also turns on.

### Requirement: The loader is a coroutine
`toml::load` SHALL read the environment through `EnvGet` and the home directory through `EnvHomeGet`, a value that is not valid Unicode read as unset, tell whether the first explicit path exists through `FsPathMeta`, tell which default layers exist and which name one file through `FsPathCanonicalize`, read the layers through `FsFileRead`, and merge and parse them without I/O. With explicit paths, it SHALL load them as layers in order, each read at the exact path the caller gives as an io-fs `FsPath`, a path that is not UTF-8 included, never through lossy text; its errors SHALL show it lossily, U+FFFD in place of each invalid sequence. Without, the default paths, lowest precedence first, SHALL be the platform's configuration directory holding `<project>/config.toml` (`$XDG_CONFIG_HOME` when absolute, else `~/.config`; `~/Library/Application Support` on macOS; `%APPDATA%` on Windows), then `~/.config/<project>/config.toml`, then `~/.<project>rc`, the home being the one `EnvHomeGet` answers; the ones that exist SHALL be loaded as layers, a file named twice, through a symbolic link or `$XDG_CONFIG_HOME` unset, once. No home and no platform directory SHALL fail with `LoadError::NoDefaultPath`.

#### Scenario: An rc file beside the platform one
- **GIVEN** `$XDG_CONFIG_HOME/test/config.toml` holding `xs = [1]` and `~/.testrc` holding `xs = [2]`
- **WHEN** the configuration of `test` is loaded
- **THEN** it holds `xs = [1, 2]`

#### Scenario: An explicit path that is not UTF-8
- **GIVEN** `-c` naming a file whose name holds the byte `0xFF`, handed as io-fs-std's `fs_path_from_std` gives it
- **WHEN** the configuration is loaded
- **THEN** that file is read, while the path's lossy text names no configuration

### Requirement: Layers merge deep
Each layer SHALL be merged over the ones before: a table key by key, an array appended to, any other value replaced by one of the same type. Values of different types at one key SHALL fail with `LoadError::Merge`, reading "Merge TOML subconfigs error: incompatible types at `{key}`, base is {type}, override is {type}", the key dotted from `$`.

### Requirement: A missing configuration names where it was looked for
`toml::load` SHALL fail with `LoadError::Missing` when the first explicit path does not exist, or when no path is given and no default path exists. Its `ConfigMissingError` SHALL carry the explicit path when given, else the platform's default path, and the app's `sample_url`, and SHALL read "No configuration found at {path}, start from the sample: {sample_url}". A first layer that exists but cannot be read SHALL fail with `LoadError::Read` naming it, one that is not UTF-8 with `LoadError::Utf8`, never as a missing configuration. A later layer that cannot be read SHALL be skipped.

#### Scenario: A mistyped explicit path
- **GIVEN** `-c /tmp/typo.toml`, the file absent
- **WHEN** the configuration is loaded
- **THEN** loading fails with "No configuration found at /tmp/typo.toml, start from the sample: <sample URL>", no environment variable read

#### Scenario: A first run
- **GIVEN** no explicit path and no default file
- **WHEN** the configuration is loaded
- **THEN** loading fails with a `ConfigMissingError` naming the platform's default path

### Requirement: An account is taken by name or as the default
`TomlConfig::take_account` SHALL take the account named, an absent or empty name meaning the one account marked default; `default` is a name like any other. An unknown name SHALL fail with `AccountError::Missing`, reading "Account `{name}` not found, the configuration holds: {names}", the names sorted and comma-separated, or "the configuration holds no account" when it holds none, followed by ", omit `-a` to take the account marked default" when the name is `default`. No account marked default SHALL fail with `AccountError::NoDefault`, reading "No default account found, name one with `-a <NAME>` or mark one with `default = true`". Several accounts marked default SHALL fail with `AccountError::SeveralDefaults` rather than pick one, reading "Several accounts are marked default ({names}), keep `default = true` on one, or name one with `-a <NAME>`", the names sorted.

#### Scenario: An unknown name
- **GIVEN** accounts `b` and `a`
- **WHEN** account `c` is taken
- **THEN** it fails with "Account `c` not found, the configuration holds: a, b"

#### Scenario: Two defaults
- **GIVEN** accounts `b` and `a`, both marked default
- **WHEN** the default account is taken
- **THEN** it fails naming `a, b`, and takes neither

#### Scenario: The name `default`
- **GIVEN** accounts `default` and `b`, `b` marked default
- **WHEN** account `default` is taken
- **THEN** it takes `default`

### Requirement: A parse error shows its position, never its line
When a single layer fails to parse or to deserialize, `toml::load` SHALL fail with `LoadError::Parse`, reading "Parse TOML config `{path}` error", caused by a `ParseError` reading "TOML parse error at line {line}, column {column}: {message}", the line and the column counted from 1, the column in characters. Configuration read from merged layers has no position: its error SHALL read "Parse TOML config error", caused by "TOML parse error: {message}". No error SHALL show the source line, which may hold a secret, whatever the key. An unknown key's message SHALL be serde's own.

#### Scenario: An unterminated string
- **GIVEN** a single file whose second line is `password.raw = "hunter2`
- **WHEN** the configuration is loaded
- **THEN** loading fails with a parse error at line 2, which holds no part of `hunter2`
