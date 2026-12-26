---
cairn: log
change: the-app-catalogue
landed: 2026-12-09
---

# The app catalogue

Phase 5 of io-free's change the-app-catalogue (io-free cairn/changes/the-app-catalogue): pimalaya-config is I/O-free, `no_std` with `alloc`, `std` only under the new `net` feature through io-free-hosts. The toml crate builds without `std` (`parse`, `serde`), so the loader stays `no_std`.

- toml: `toml::load` is a coroutine (`EnvGet` for the default locations and the marked fields, `FsPathCanonicalize` for which layers exist and which name one file, `FsFileRead`), merging and parsing pure; `TomlConfig` keeps the project's name, sample URL and accounts. `LoadError` replaces anyhow. The default paths come from the environment (`XDG_CONFIG_HOME`, `HOME`, `APPDATA`, `USERPROFILE`), not dirs. `removed_key!`, `toml::Removed` and the filtering of removed keys out of an unknown key's error are removed: no consumer used them, and the owner ruling of 2026-11-14 refuses unknown and removed keys through serde alone.
- shell (new spec): `shell::expand` over a lookup; `shell::expanded` and `shell::expanded_opt` mark a field (`deserialize_newtype_struct` under a private name), which the loader answers by deserializing through a wrapper (src/toml/expand.rs) carrying the environment. A pass records the variables it misses, the loader reads them through `EnvGet` and deserializes again, so only the names marked fields hold are read. A field buffered by serde (`flatten`, untagged or internally tagged enums) is read as written: the wrapper cannot reach serde's buffer.
- secret: `Secret::resolve` and `SecretResolver::resolve` yield `ProcessExec`, the terminal left to the host; `SecretResolver::get` answers a `Secret` without I/O, so one resolver filled before any session is shared by every worker. `SecretError` is a struct; a command ended by a signal reads "{program} ended by a signal".
- notify: `Notification` is `{ summary, body }`, sent through `NotifySend`; notify-rust and the `notify` and `vendored` features are gone.
- net (new spec): `TlsConfig` (moved from the TLS table requirement of toml, which ruled on 2026-11-20 that every binary repeats it: a binary reading no extra key now takes this type) and `ProxyConfig`, projected onto io-free-hosts' `NetProfileView`; replaces himalaya src/proxy.rs and carillon src/config/proxy.rs, and the copies in calendula, cardamum, unfog and neverest.
- duration: always compiled, on `core::time::Duration`. command: `argv` is how a command runs; `shell`, `to_command` and the `Command` adapter are removed.

Tests, all features: 75 unit and 2 doctests before, 54 unit and 22 integration after; default features 40 and 22, none 29 and 11 (0 before). tests/load.rs runs over io-free-hosts' fs module in temporary directories and a scripted env module, tests/secret.rs and tests/notify.rs over scripted modules.

Capabilities moved: toml, shell (added), secret, notify, net (added), duration, command.
