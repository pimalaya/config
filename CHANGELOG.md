# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Added `secret::SecretResolver::forget`, which drops the value of a command a server refused, so that its next resolution runs it again; a literal keeps its value.

- Added to the toml spec the keys of the TLS table every binary repeats: `tls.provider`, `tls.rustls.crypto`, `tls.cert`, `tls.client.cert`, `tls.client.key`, the account's `tls` inherited field by field by each `<backend>.tls`, an unknown key refused by serde alone.

- Added `command::CommandConfig::argv`, the program then its arguments a command runs, the platform shell and its flag first for a shell line.

- Added `toml::load`, the loader as an io-free coroutine.

  It takes its explicit paths as io-fs `FsPath`s, read exactly, a path that is not UTF-8 included (io-fs-std's `fs_path_from_std` gives one from a `Path`). It yields `EnvGet` for the default locations and the variables a marked field names (a value that is not valid Unicode read as unset), `FsPathMeta` for whether the first explicit path exists, `FsPathCanonicalize` for which default layers exist and which name one file, and `FsFileRead` for the layers; merging and parsing are pure. It fails with `toml::LoadError`, `LoadError::Missing` holding the `ConfigMissingError`.

- Added the `shell` module: `shell::expand` over a lookup of the variables and one of the home directory, and the deserializers `shell::expanded` and `shell::expanded_opt` for any field built from a `String` (a `PathBuf` included), which the loader expands from the environment it reads. Read any other way, or under `flatten`, an untagged or an internally tagged enum, a value stays as written.

- Added `secret::Secret::resolve` and `secret::SecretResolver::resolve`, coroutines running a secret command through `ProcessExec`, and `SecretResolver::get` and `SecretResolver::insert`: a resolver filled before any session answers every worker without I/O.

- Added `notify::Notification::send`, a coroutine sending the notification through `NotifySend`, and `Notification::sound_name`, the freedesktop sound a caller asks (an `AUDIO` alarm's `alarm-clock-elapsed`), never read from a table.

- Added the `net` cargo feature and module: the `ProxyConfig` and `TlsConfig` tables (`TlsConfig::inherit`), which need no network crate, so a build with no network backend parses them as one with.

- Added the `net-std` cargo feature and the `net::view` module: the projection of the tables onto io-net-std's net view, `From<&TlsConfig> for Tls`, `ProxyConfig::to_net_proxy`, `net::view::profile_view` and `net::view::ProxyConfigError`.

### Changed

- **BREAKING**: Changed the crate to `no_std` with `alloc`, `std` coming only with the `net` feature, for the paths of its tables.

- **BREAKING**: Changed `toml::TomlConfig` to the project's name, sample URL and accounts: `load`, `from_paths`, `from_paths_or_default`, `from_default_paths`, `target_path`, `default_path`, `default_paths` and `valid_default_paths` are replaced by `toml::load`, and `take_account` stays.

  `ConfigMissingError::path` is a `String`. `AccountError` keeps its variants and messages.

- **BREAKING**: Changed the default paths to come from the environment through `EnvGet`: `$XDG_CONFIG_HOME` when absolute, else `~/.config` (`~/Library/Application Support` on macOS, `%APPDATA%` on Windows), the home being the one the host knows, asked through `EnvHomeGet`: `HOME` (`USERPROFILE` on Windows), else the system's, as before.

- **BREAKING**: Changed `secret::SecretError` to a struct holding the `command` and the `reason`: a command that cannot start reports the host's reason, one ended by a signal "{program} ended by a signal". The command's input is the host's decision.

- **BREAKING**: Changed `secret::SecretResolver::resolve` to take the secret by reference, and `SecretResolver::get` to take a `Secret`, a literal answering itself.

- **BREAKING**: Changed `notify::Notification` to the crate's own `{ summary, body }`, a plain field type: no `#[serde(with = "pimalaya_config::notify")]`. `NotificationTemplate::render` always renders.

- Changed the `duration` and `command` modules to build in every feature set.

### Removed

- **BREAKING**: Removed `toml::shell_expanded_string`, `toml::shell_expanded_path` and `toml::opt_shell_expanded_path`, replaced by `shell::expanded` and `shell::expanded_opt`.

- **BREAKING**: Removed `toml::Removed`, the `removed_key!` macro and the filtering of removed keys out of an unknown key's error: unknown and removed keys are refused through serde's `deny_unknown_fields` alone.

- **BREAKING**: Removed `Secret::get` and `secret::de`.

- **BREAKING**: Removed `command::shell`, `CommandConfig::to_command` and the `std::process::Command` serde adapter: a caller builds its process from `CommandConfig::argv`.

- **BREAKING**: Removed the `notify::deserialize` and `notify::serialize` adapter, `NotificationTemplateError::MissingFeature`, and notify-rust: the application's notify module shows the notification.

- **BREAKING**: Removed the `secret`, `notify` and `vendored` cargo features, and the anyhow, dirs, shellexpand, thiserror and notify-rust dependencies.

## [0.6.0] - 2026-11-18

### Added

- Added `Display` for `command::CommandConfig`, the command as a user would type it.

- Added `command::Timeout`, the optional `timeout` of a hook command.

  It reads as a duration (`"90s"`, `"5m"`, `90`), refuses zero, and has no default; its caller sends `SIGTERM` when it passes, then kills the command after `Timeout::GRACE`.

### Changed

- **BREAKING**: Changed `secret::SecretError::Output` to a struct variant naming the `command` that failed beside its `reason`.

  Its message ends with ", run `<command>` yourself to see why", the command as configured, never its output.

- Changed the `duration` module to build with the `secret` feature as well as `toml`.

### Fixed

- Fixed a refused `Secret` echoing its value.

  A bare value where a table belongs fails with "a secret is a table: `raw` for a literal value, `command` for a command printing it", a `raw` holding no string with "a secret's `raw` is a string".

- Fixed `toml::TomlConfig` parse errors printing the source line, which may hold a secret.

  They read "TOML parse error at line {line}, column {column}: {message}", or "TOML parse error: {message}" when merged files lose the position.

- Fixed `notify::NotificationTemplate::render` writing a value into a notification as markup.

  A value has `&`, `<`, `>`, `"` and `'` escaped where the daemon reads markup (XDG platforms), a line break or a tab turned into a space, and other control and bidirectional override characters dropped; the template's own text is kept as written.

## [0.5.2] - 2026-11-15

### Fixed

- Fixed an unknown key's error listing the removed keys among the ones to pick from: `toml::TomlConfig` loading leaves out of serde's "expected one of ..." every key the table refuses as removed, and keeps listing a key the same type reads in another table.

## [0.5.1] - 2026-11-15

### Added

- Added `toml::Removed`, the one sentence refusing a removed configuration key or table by name.

  It reads "The `<name>` key is removed, <why>: <instead>, see MIGRATION.md", `table` for a table; `error` answers it as a serde error.

- Added the `removed_key!` macro, declaring the type of a field that refuses a removed key with that sentence.
- Added the `duration` serde adapter for a `std::time::Duration` written as an integer of seconds or as a number and its unit (`"90d"`), and `duration::option` for an `Option<Duration>`.

### Fixed

- Fixed `sample::variants` taking a secret's `cmd`, the alias of `command`, apart from its `raw`, which left both active in a variant.

## [0.5.0] - 2026-11-15

### Changed

- Changed `TomlConfig::take_account` to read `default` as a name like any other: an absent or empty name takes the account marked default, and `-a default` now takes the account named `default`, failing with a hint to omit `-a` when there is none. **Breaking.**

### Fixed

- Fixed a failing secret command exposing its standard output, where the secret comes out, through `SecretError`: the error now carries its standard error, or its program and exit status when it wrote none ([pimalaya/config#1](https://github.com/pimalaya/config/pull/1)).

## [0.4.1] - 2026-11-13

### Fixed

- Fixed the secret command not reading the terminal, which hung commands prompting for a password ([pimalaya/config#2](https://github.com/pimalaya/config/issues/2)).

## [0.4.0] - 2026-11-11

### Added

- **BREAKING**: Added the required `toml::TomlConfig::sample_url`, the documented sample configuration a missing one points to.
- **BREAKING**: Added the required `toml::TomlConfig::accounts`, every account name with whether it is marked default.
- Added `toml::TomlConfig::load`, failing with a `toml::ConfigMissingError` when no configuration exists.

  The error names the path looked for, the first `-c` one or the default location, and the sample URL.

- Added `toml::AccountError`, the unknown, missing default and several default accounts `toml::TomlConfig::take_account` refuses.
- Added the `sample` cargo feature and `sample::variants`, the variants a user may write from a documented sample configuration, for its tests.

### Changed

- **BREAKING**: Changed `toml::TomlConfig::take_account` to answer the account or a `toml::AccountError`, never `Ok(None)`.

  An unknown name lists the accounts the configuration holds, sorted, and several accounts marked default are refused rather than one picked at random.

### Removed

- **BREAKING**: Removed the required `toml::TomlConfig::take_default_account`: `take_account` finds the default through `accounts`.
- **BREAKING**: Removed `toml::to_string`, the compact serializer of the wizards.

## [0.3.1] - 2026-11-11

### Added

- Added `notify::NotificationTemplate`, a notification whose summary and body hold variables in the shell's syntax (`$name`, `${name}`, `${name:-default}`, `$$`).

  It reads the table `notify::Notification` reads. `render` fills the variables through a lookup the caller gives, `check` refuses a variable the caller does not declare, and a malformed `${...}` is refused when the template is read.

### Changed

- Changed the shell expansion of `toml::shell_expanded_string` and the path deserializers to take the home directory from dirs 7 rather than shellexpand's `tilde` feature, which pinned dirs 6: a binary carries one dirs version.

## [0.3.0] - 2026-11-03

### Added

- Added `toml::TomlConfig::default_paths`, every default config path candidate.
- Added `toml::TomlConfig::valid_default_paths`, the existing default paths, deduplicated.

### Changed

- **BREAKING**: Changed `toml::TomlConfig` to load every existing default path as a layer, not only the first.

  `$HOME/.<project>rc` merges last and overrides the platform files. A file reached by two paths is read once.

- Changed TOML read and parse errors to name the failing config file.

### Removed

- **BREAKING**: Removed `toml::TomlConfig::first_valid_default_path`, replaced by `valid_default_paths`.

### Fixed

- Fixed the empty `Secret command error` of a command failing silently ([pimalaya/himalaya#745](https://github.com/pimalaya/himalaya/issues/745)).

  A `secret-tool lookup` missing its entry prints nothing. The error now names the program and its exit status.

## [0.2.1] - 2026-10-02

### Added

- Added `toml::opt_shell_expanded_path`, the optional variant of `toml::shell_expanded_path`.

## [0.2.0] - 2026-08-29

### Added

- Added `command::CommandConfig`, a shell line or a program and its arguments, as the configuration wrote it.

  Unlike `std::process::Command`, it is comparable, hashable and clonable. `to_command` builds the runnable command.

- Added `secret::SecretResolver`, running each distinct secret command once.

  A `pass` entry shared by an account's IMAP and SMTP tables now costs one key unlock.

### Changed

- **BREAKING**: Changed `secret::Secret::Command` to carry a `command::CommandConfig` instead of a `std::process::Command`.

  Configuration files parse and serialize unchanged.

- Changed secret command resolution to log its spawn duration at `debug`.

### Fixed

- Fixed `toml::TomlConfig::target_path` naming the platform path while another default file is in effect.

  A wizard writing there shadowed every account of an existing `$HOME/.<project>rc`. It now names the file in effect.

## [0.1.4] - 2026-08-14

### Changed

- Raised the minimum supported Rust version from 1.87 to 1.89.

  The `notify` feature reaches `time`, whose RUSTSEC-2026-0009 fix needs 1.88.

## [0.1.3] - 2026-08-14

### Changed

- Changed the `notify` module to compile without the `notify` feature.

  `notify::Notification` then holds nothing, and reading, writing or showing one fails with an error naming the feature.

- Changed serde to a non-optional dependency.

## [0.1.2] - 2026-08-14

### Added

- Added the `notify` serde adapter, reading a `notify_rust::Notification` from a summary and a body.

  It sits behind the `notify` feature. The `vendored` feature forwards to notify-rust for platforms without a system D-Bus.

## [0.1.1] - 2026-07-25

### Added

- Added `toml::to_string`, a TOML serializer tuned for wizard output.

  Per-account tables are the only headers, every other table is flattened into dotted keys, and empty tables are dropped.

## [0.1.0] - 2026-07-16

### Changed

- Changed the toml dependency from 0.8 to 1.1.
- Replaced the `serde-toml-merge` dependency with an inlined deep-merge.
- Relicensed under `MIT OR Apache-2.0`.
- Gated the `anyhow` and `log` dependencies behind the `toml` feature.

### Fixed

- Fixed `toml::shell_expanded_string` and `toml::shell_expanded_path` failing on borrowed strings.

## [0.0.2] - 2026-07-13

### Added

- Added `command::shell`, building a platform-shell command.

### Changed

- Changed the `command` serde adapter to write a shell command back as its bare command line.

## [0.0.1] - 2026-06-06

### Added

- Added the `toml::TomlConfig` loader trait.

  It deep-merges TOML files from explicit or default paths, and maps a missing file to `Ok(None)` to drive a wizard.

- Added `secret::Secret`, a literal value or a shell command output, resolved lazily.
- Added the `command` serde adapter, reading a `std::process::Command` from a shell line or a program and its arguments.
- Added `toml::shell_expanded_string` and `toml::shell_expanded_path`, expanding environment variables in config fields.

[unreleased]: https://github.com/pimalaya/config/compare/v0.6.0..HEAD
[0.6.0]: https://github.com/pimalaya/config/compare/v0.5.2..v0.6.0
[0.5.2]: https://github.com/pimalaya/config/compare/v0.5.1..v0.5.2
[0.5.1]: https://github.com/pimalaya/config/compare/v0.5.0..v0.5.1
[0.5.0]: https://github.com/pimalaya/config/compare/v0.4.1..v0.5.0
[0.4.1]: https://github.com/pimalaya/config/compare/v0.4.0..v0.4.1
[0.4.0]: https://github.com/pimalaya/config/compare/v0.3.1..v0.4.0
[0.3.1]: https://github.com/pimalaya/config/compare/v0.3.0..v0.3.1
[0.3.0]: https://github.com/pimalaya/config/compare/v0.2.1..v0.3.0
[0.2.1]: https://github.com/pimalaya/config/compare/v0.2.0..v0.2.1
[0.2.0]: https://github.com/pimalaya/config/compare/v0.1.4..v0.2.0
[0.1.4]: https://github.com/pimalaya/config/compare/v0.1.3..v0.1.4
[0.1.3]: https://github.com/pimalaya/config/compare/v0.1.2..v0.1.3
[0.1.2]: https://github.com/pimalaya/config/compare/v0.1.1..v0.1.2
[0.1.1]: https://github.com/pimalaya/config/compare/v0.1.0..v0.1.1
[0.1.0]: https://github.com/pimalaya/config/compare/v0.0.2..v0.1.0
[0.0.2]: https://github.com/pimalaya/config/compare/v0.0.1..v0.0.2
[0.0.1]: https://github.com/pimalaya/config/compare/root...v0.0.1
