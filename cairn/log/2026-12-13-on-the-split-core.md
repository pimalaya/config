---
cairn: log
change: on-the-split-core
landed: 2026-12-13
---

# On the split core

pimalaya-config follows io-free's change the-core-knows-no-request (io-free cairn/changes/the-core-knows-no-request, rulings of 2026-12-13): io-free keeps the coroutine machinery and defines no request, the requests moving to one crate per domain and the hosts out of io-free-hosts to one crate per domain and host. Nothing pimalaya-config does changes; the paths it names moved.

`EnvGet` comes from io-env, `FsPath`, `FsError`, `FsFileRead`, `FsPathMeta` and `FsPathCanonicalize` from io-fs, `ProcessCommand` and `ProcessExec` from io-process, `NotifySend`, `NotifySendParams` and `NotifySendError` from io-notify, instead of io-free's modules. The coroutines ask them through the extension traits `EnvAsk`, `FsAsk`, `ProcessAsk` and `NotifyAsk`. The `net` module projects onto io-net-std's `view::NetProfileView`, `proxy::NetProxy` and `tls::Tls` instead of io-free-hosts' `net::view`, `net::proxy` and `tls`.

Cargo.toml: io-free-hosts out. io-env, io-fs, io-process and io-notify are plain dependencies beside io-free, as io-free was. The `net` feature keeps its name and pulls io-net-std with `default-features = false` and no TLS provider, as it pulled io-free-hosts with `net` alone; the TLS provider stays the application's choice. One difference: io-net-std always builds its std socket host, which io-free-hosts built only with its `std` feature, so a build with `net` compiles more code, but pulls no third-party crate it did not. The dev-dependency on io-free-hosts' std fs module becomes io-fs-std. Each is pinned by git in `[patch.crates-io]` as io-free is, io-net beside them for io-net-std.

The tests' scripted env, process and notify modules name their slot `io_env::EnvSlot`, `io_process::ProcessSlot` and `io_notify::NotifySlot`; tests/load.rs serves fs with io-fs-std and builds its exact path with `io_fs_std::fs_path_from_std`.

Tests: unchanged, 78 with all features (54 unit, 12 load, 3 notify, 9 secret), 64 with the defaults, 41 with none, 47 with `net` alone, 49 with `sample` alone, 64 with `toml` alone; on io-free and the split crates by path.

Capabilities moved: toml, secret, notify, command, net (paths and dependencies only).
