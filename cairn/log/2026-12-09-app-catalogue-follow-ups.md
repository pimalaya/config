---
cairn: log
change: app-catalogue-follow-ups
landed: 2026-12-09
---

# App catalogue follow-ups

Owner-requested fixes after the app catalogue (io-free cairn/changes/the-app-catalogue, journal "Follow-ups noted"), under the owner's principle that the catalogue is internal machinery: no user-visible behaviour changes.

Exact configuration paths. `toml::load` takes `&[FsPath]` instead of `&[String]`: io-free's `FsFileRead` and `FsPathMeta` now carry any path the platform spells, so a `-c` path that is not UTF-8 is read at its exact path again, as the loader read a `PathBuf` before the catalogue, where mml and carillon decoded it lossily since. The first explicit path is checked with `FsPathMeta`, as the old loader checked it with `fs::metadata`, instead of `FsPathCanonicalize`, which cannot answer a canonical path that is not UTF-8; the default layers keep `FsPathCanonicalize` for their deduplication. Errors keep `String` paths, shown lossily as `Path::display` showed them. `load` now also asks `Yields<FsPathMeta>`, which every fs module serving the group answers.

`EnvGet` answers `Result<Option<String>, EnvGetError>`: the loader reads a value that is not valid Unicode as unset (`.ok().flatten()`), as it did through `EnvGet` before. One difference from the loader before the catalogue stays: a field `${X:-default}` whose `X` is not valid Unicode takes the default, where shellexpand left the whole value as written; a non-Unicode `HOME` gives no default path, where the dirs crate built one from the OS string.

Notification sound. `notify::Notification` gains `sound_name: Option<String>`, never read from a table (the keys stay `summary` and `body`) and `None` from `render`, set by the caller; `Notification::send` passes it in `NotifySendParams`, so carillon's `AUDIO` alarm asks `alarm-clock-elapsed` again, as its notify-rust notification did.

The `net` helpers build no view: `profile_view` still answers a `NetProfileView`, the module doc now saying that the application shares its `NetView` with the net module as an `Arc<NetView>`.

Tests: 76 at 12d684f, 78 passed now with all features, on io-free, io-free-hosts, io-socks and io-http by path. New: a `-c` path that is not UTF-8 read exactly while its lossy text is missing, its `ConfigMissingError` showing it lossily (tests/load.rs), and a notification sending its sound name (tests/notify.rs). Cargo.lock lost a stale `[[patch.unused]]` io-oauth entry at the first build.

Capabilities moved: toml, notify.
