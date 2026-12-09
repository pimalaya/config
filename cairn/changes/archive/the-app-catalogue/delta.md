---
cairn: delta
change: the-app-catalogue
---

## ADDED Requirements

### Requirement: The crate is I/O-free (crate)
The crate SHALL be `no_std` with `alloc`, and SHALL reach the system only through io-free requests its coroutines yield: `EnvGet`, `FsPathCanonicalize`, `FsFileRead`, `ProcessExec` and `NotifySend`. `std` SHALL come in only with the `net` feature, through the view types of io-free-hosts.

### Requirement: The loader is a coroutine (toml)
`toml::load` SHALL read the environment through `EnvGet`, tell whether a layer exists and which layers name one file through `FsPathCanonicalize`, read the layers through `FsFileRead`, and merge and parse them without I/O. The default paths, lowest precedence first, SHALL be the platform's configuration directory holding `<project>/config.toml` (`$XDG_CONFIG_HOME` when absolute, else `~/.config`; `~/Library/Application Support` on macOS; `%APPDATA%` on Windows), then `~/.config/<project>/config.toml`, then `~/.<project>rc`, the home being `HOME` (`USERPROFILE` on Windows); the ones that exist SHALL be loaded as layers, a file named twice once. No home and no platform directory SHALL fail with `LoadError::NoDefaultPath`.

### Requirement: The loader expands the marked fields from the environment it reads (shell)
A field read through `shell::expanded` or `shell::expanded_opt` and loaded through `toml::load` SHALL be expanded by `shell::expand` from the values of the variables it names, each read through `EnvGet` once per load; no variable that no marked field names SHALL be read. The same field read through any other deserializer, or buffered by serde (`flatten`, an untagged or an internally tagged enum), SHALL be read as written.

### Requirement: A resolver filled once answers every worker (secret)
`SecretResolver::get` SHALL answer a literal `Secret` with its value and a command with the value the resolver ran or was handed, `None` otherwise, with no I/O, so that a resolver filled before any session is shared read-only by every worker.

### Requirement: A notification is sent through the notify module (notify)
`Notification::send` SHALL yield one `NotifySend` holding the summary and the body, and answer the host's reply.

### Requirement: The network tables project onto the net view (net)
`net::TlsConfig` and `net::ProxyConfig` SHALL read the keys of the TLS and proxy tables, refusing any other through `deny_unknown_fields`. `From<&TlsConfig> for Tls`, `ProxyConfig::to_net_proxy` and `net::profile_view` SHALL project them onto io-free-hosts' `NetProfileView`, an absent proxy table reading the environment's proxy.

## MODIFIED Requirements

### Requirement: Shell-expanded strings (toml, moved to shell)
Expansion is `shell::expand` over a lookup, the variables through `EnvGet`, the home through `HOME` (`USERPROFILE` on Windows) rather than dirs.

### Requirement: A missing configuration names where it was looked for (toml)
`toml::load` fails with `LoadError::Missing`, the `ConfigMissingError` naming the first explicit path or the platform's default path.

### Requirement: A parse error shows its position, never its line (toml)
The error is `LoadError::Parse`, its source the `ParseError`.

### Requirement: Every binary spells its TLS table alike (toml, moved to net)
The table is `net::TlsConfig` of this crate, which a binary reading no extra key takes as is.

### Requirement: The secret command reads a terminal, never piped input (secret)
The command's input is the host's: `Secret::resolve` asks `ProcessExec` with no input, io-free-hosts' process module lending the terminal when there is one.

### Requirement: A failing secret command never reports its standard output (secret)
A command ended by a signal fails with "{program} ended by a signal", one that cannot start with the host's reason.

### Requirement: A notification template reads as a notification does (notify)
No cargo feature decides it.

### Requirement: Durations (duration)
Always compiled, on `core::time::Duration`.

## REMOVED Requirements

### Requirement: One dirs version (toml)
No dirs and no shellexpand dependency remain.

### Requirement: A removed key is refused in one sentence (toml)
`removed_key!` and `toml::Removed` are removed (owner ruling of 2026-11-14: serde's `deny_unknown_fields` alone).

### Requirement: An unknown key lists no removed one (toml)
Nothing is removed by name any more.

### Requirement: No consumer needs a cfg (notify)
No `notify` feature remains.
