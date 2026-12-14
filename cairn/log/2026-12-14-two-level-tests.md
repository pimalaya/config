---
cairn: log
change: two-level-tests
landed: 2026-12-14
---

# Two test levels, first pass

pimalaya-config follows GUIDELINES tests-002 and the family rulings of io-free cairn/changes/family-two-level-tests (ruling 11: a module standing in for a host inside an `app!` catalogue is a fake). The change stays `active`: Q1 (the `sample` feature), Q3 (the D row), Q4 (the `Send` checks), Q5 and Q6 (gaps 2 and 3) and the `test` arm of `extern crate std` in src/lib.rs wait on the owner.

## What landed

- The three fakes are gone: `EnvScripted` (tests/load.rs), `NotifyScripted` (tests/notify.rs, deleted with the file) and `ProcessScripted` (tests/secret.rs): 152 lines of fake modules and 16 of canned-output builders.
- Their coroutines are driven by hand in the closing test module of their file, each writing its own driver (a `Pump` over a test `vocab!`, each yield answered in process and recorded): src/toml.rs over `EnvGet`, `FsPathMeta`, `FsPathCanonicalize` and `FsFileRead` (the seven `toml::load` rows, which now also pin the order of the requests), src/secret.rs over `ProcessExec` (the seven `Secret::resolve` and `SecretResolver::resolve` rows), src/notify.rs over `NotifySend` (the three `Notification::send` rows).
- Two branches no test reached are covered: a variable that is not valid Unicode read as unset, and a later layer that cannot be read or is not UTF-8 skipped.
- The parse error's position and redaction is a pure test of `Document::new` then `Document::deserialize` in src/toml.rs; the resolver shared by threads is a pure test of `SecretResolver::insert` then `get` in src/secret.rs, whose test module declares `extern crate std;` itself.
- tests/load.rs runs on io-fs-std and io-env-std: its two integration rows (a first layer that cannot be read, a path that is not UTF-8), with the merge error and the `Send` check held there by Q3 and Q4.
- tests/secret.rs runs on io-process-std (gap 1): real programs through `/bin/sh` giving the first of CRLF lines, reading no input, failing with stderr as the reason and stdout kept out, failing silent with exit status 7, killed by a signal, unable to start, and a resolver running one command once, counted in a temporary file; the `Send` check stays there (Q4).
- io-env-std and io-process-std are new dev-dependencies, pinned by git as the other family crates are.

The default-path tests are gated on Unix but macOS, the branch of `default_paths` they pin (macOS reads `~/Library/Application Support`, so the old `cfg(unix)` gate could not hold there). `a_rendered_template_is_sent_through_the_notify_module` is now `a_rendered_template_is_sent_as_one_notification`.

## Counts

Per binary, before then after, with `--all-features`: lib 55 then 76, load 12 then 4, notify 3 then gone, secret 9 then 8 (79 then 88). With the default features: lib 40 then 61, load 12 then 4, notify 3 then gone, secret 9 then 8 (64 then 73). Every test that left tests/ is in src/ under its name (but the one renamed above); none was deleted.

Capabilities moved: none (tests only, spec unchanged). No CHANGELOG entry: nothing a user sees changed.
