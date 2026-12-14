---
cairn: log
change: the-tables-need-no-network
landed: 2026-12-14
---

# The tables need no network

The owner's ruling of 2026-12-14: a build that talks to no network compiles no network host, and every build parses the same configuration. The `net` feature modelled the `tls` and `proxy` tables only together with their projection onto io-net-std's view, so an application built with no network backend (Himalaya, Cardamum, Calendula and Carillon with their local backends alone) could not read them without compiling io-net-std, and loaded them unread (serde's `IgnoredAny`): a malformed table was accepted there and refused by a network build. The tables need no network crate, only `std` for the paths they hold; the projection does.

## What landed

- Cargo.toml: `net` brings `serde/std` alone, the tables; `net-std` turns on `net` and io-net-std, the projection. Neither is an alias of the other: `net` is for a binary reading the tables, `net-std` for one connecting with them. The lock is untouched.
- src/net.rs keeps the tables and their serde validation (`TlsConfig` and `TlsConfig::inherit`, `TlsClientConfig`, `TlsProviderConfig`, `RustlsConfig`, `RustlsCryptoConfig`, `ProxyConfig`), unchanged, and declares `view` under `net-std`.
- src/net/view.rs, new: what names io-net-std, moved unchanged from src/net.rs: `ProxyConfigError`, `From<&TlsConfig> for Tls`, `ProxyConfig::to_net_proxy` and `profile_view`. The public paths of the two free items moved: `net::profile_view` is `net::view::profile_view`, `net::ProxyConfigError` is `net::view::ProxyConfigError`; the method keeps its path.
- Tests: the inheritance test keeps its inheritance asserts in src/net.rs, its projection asserts moving to a test of their own in src/net/view.rs (`an_inherited_table_projects_onto_its_profile`); the unknown key test stays in src/net.rs, the four proxy projection tests move to src/net/view.rs.
- Docs: src/lib.rs, cairn/spec/net.md (the requirement "The tables need no network crate", the projection behind `net-std`, the proxy URL and credentials checked only when projected), cairn/spec/toml.md (`std` with `net`), README.md, CONTRIBUTING.md (its feature list, which still named the removed `secret` and `notify` features), CHANGELOG.md (the unreleased `net` entry split into `net` and `net-std`).

The validation of a network build does not change: serde refuses the same keys with the same messages, and `to_net_proxy` the same URLs and credentials. A build with `net` alone checks the proxy URL and its credentials nowhere, the URL parser being io-net-std's, and connects with none.

## Checks

- Tests (`--locked`), before and after: 64 by default (40 unit, 12 load, 3 notify, 9 secret) and 64 with `toml` alone, unchanged; 41 with no feature and 49 with `sample` alone, unchanged; 78 with all features before, 79 after (55 unit), the inheritance test split in two; 47 with `net` before, 48 with `net-std` after (36 unit) and 43 with `net` alone (31 unit), the two table tests.
- Clippy with `-D warnings` and `--all-targets` clean by default, with all features, with no feature, and with `net`, `net-std`, `sample` and `toml` alone. Rustdoc with `-D warnings` and all features clean. `cargo fmt --check` and `cargo deny check` clean. `cargo tree -e normal --no-default-features --features net,toml` lists no io-net-std, io-http, io-socks, rustls or native-tls.
- The consumers, built against this tree by an untracked path patch: Himalaya, Cardamum, Calendula and Carillon take `net` in every build and `net-std` from their network backend features, and read the tables in every build (their logs of the same change id); neverest and ortie, network only, take `net-std` and import `net::view::profile_view`, their suites unchanged.

Capabilities moved: net, toml (the `std` line).
