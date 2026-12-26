---
cairn: change
id: the-app-catalogue
status: landed
created: 2026-12-09
---

# The app catalogue

Phase 5 of io-free's change the-app-catalogue (io-free cairn/changes/the-app-catalogue, owner rulings of 2026-12-09): pimalaya-config becomes the applications' I/O-free domain layer, std only through io-free-hosts.

## Why

The crate was deliberately std: it read files, spawned secret commands, read the environment and showed notifications itself, so an application on io-free's `app!` still had a second, hidden host inside its configuration crate. Every application also repeated the same proxy and TLS glue (himalaya src/proxy.rs, carillon src/config/proxy.rs, and their copies in calendula, cardamum, unfog, neverest), turning a configuration into pimalaya-stream values the net module of io-free-hosts replaces.

## What

- `no_std` + `alloc` at the core. `std` comes in only with the `net` feature, through io-free-hosts, whose view types hold `PathBuf` and `std` maps. The toml crate builds without `std` (`parse` and `serde` only), so the loader stays `no_std` too: no dependency needs `std` but io-free-hosts.
- `duration`: pure, on `core::time::Duration`, always compiled.
- `toml::load`: a coroutine yielding `EnvGet` (the XDG and home directories, the variables a shell-expanded field names), `FsPathCanonicalize` (whether a layer exists, and two paths to one file) and `FsFileRead`. Parsing, merging and account resolution stay pure. The loader replaces the static methods of `TomlConfig`, which keeps the project's name, sample URL and accounts.
- `shell`: the expansion of `$name`, `${name}`, `${name:-default}` and a leading `~`, a pure function over a lookup, and the deserializers `shell::expanded` and `shell::expanded_opt` (any `T: From<String>`, so a `String` and a `PathBuf` alike). The loader answers them from the values it read through `EnvGet`, by deserializing through a wrapper that recognizes them; read outside the loader, a value stays as written.
- `secret`: `Secret::resolve` and `SecretResolver::resolve` are coroutines yielding `ProcessExec`; `SecretResolver::get` answers a `Secret` without I/O, so a resolver filled once before any session is shared read-only by every worker (`Arc`).
- `notify`: `Notification` is the crate's own `{ summary, body }`, sent with `Notification::send` through `NotifySend`; notify-rust, the `notify` and `vendored` features go.
- `net` (feature): the family's `ProxyConfig` and `TlsConfig` shapes, `TlsConfig::inherit`, and their projection onto io-free-hosts' `NetProfileView` (`From<&TlsConfig> for Tls`, `ProxyConfig::to_net_proxy`, `net::profile_view`).
- Removed: `removed_key!` and `toml::Removed` (no consumer, and the 2026-11-14 owner ruling refuses unknown and removed keys through serde alone), the unknown-key filtering they needed, `command::shell`, `CommandConfig::to_command` and the `std::process::Command` serde adapter (a caller builds its `Command` from `CommandConfig::argv`), the `secret` feature, anyhow, dirs, shellexpand, thiserror and notify-rust.

Breaking, for the next release (the version is left to the owner).

## Rulings this reverses

- 2026-11-20 ruling A1 kept the TLS table a type repeated per binary. The table is now also a type of this crate, `net::TlsConfig`, which a binary reading no extra key takes as is; one reading more keys still writes its own and maps it.
- "Deliberately std" (lib header): I/O-free, std only through io-free-hosts.

## Consumers moved

himalaya, neverest, calendula, cardamum, carillon, comodoro, ortie, sirup, unfog and mml (phase 6 of io-free's change).
