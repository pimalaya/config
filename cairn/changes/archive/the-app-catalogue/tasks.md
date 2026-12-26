---
cairn: tasks
change: the-app-catalogue
---

- [x] `no_std` + `alloc` at the core, `std` only under `net` (io-free-hosts)
- [x] `duration` pure, always compiled
- [x] `toml::load` as a coroutine (`EnvGet`, `FsPathCanonicalize`, `FsFileRead`), merging and parsing pure
- [x] `shell`: expansion over a lookup, marked fields expanded by the loader from `EnvGet`
- [x] `Secret::resolve` and `SecretResolver::resolve` yielding `ProcessExec`, `SecretResolver::get` answering workers without I/O
- [x] `Notification::send` through `NotifySend`, notify-rust removed
- [x] `net`: `ProxyConfig`, `TlsConfig`, their projection onto `NetProfileView`
- [x] `removed_key!`, `toml::Removed`, `command::shell`, `to_command` and the `Command` adapter removed
- [x] Tests over scripted modules and io-free-hosts' fs module in temporary directories
- [x] README, lib header, CHANGELOG
- [x] Spec folded, log, archived
