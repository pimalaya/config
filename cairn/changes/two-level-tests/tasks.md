---
cairn: tasks
change: two-level-tests
---

# Tasks

- [ ] Owner rulings on Q1, Q3, Q4, Q5 and Q6 of proposal.md (sample feature, the D row, the `Send` checks, child-process environment, notify daemon placement and CI)
- [x] Q2 (per-file drivers): settled by tests-002, a driver shared across modules would be a `cfg(test)` item outside the test modules; each of src/toml.rs, src/secret.rs and src/notify.rs writes its own
- [x] Q7 (host dev-dependencies): settled by ruling 11 and the run brief of 2026-12-14, io-env-std and io-process-std added; no notify host (a real daemon needs a session bus, Q6)
- [x] Before counts: `cargo test --all-features` and `cargo test` (default features) per binary, recorded (lib 55 and 40, load 12, notify 3, secret 9)
- [x] U: src/toml.rs `mod tests`, pure `Document::new` then `Document::deserialize` replacing `a_parse_error_shows_its_position_never_its_line` (one layer keeps path and line, merged has neither, no value echoed)
- [x] U: src/secret.rs `mod tests`, `SecretResolver::insert` then `get` from two threads behind an `Arc` replacing `a_filled_resolver_is_shared_by_every_worker` (`extern crate std;` inside the test module)
- [ ] U: the two `Send` checks per Q4; meanwhile kept in tests/load.rs and tests/secret.rs over the `AppVocab` of real hosts (`fs: io_fs_std; env: io_env_std`, `process: io_process_std`), the alternative Q4 names, so that no fake stays
- [ ] D: delete `layers_of_different_types_at_one_key_are_refused` (covered by src/toml.rs `incompatible_types_are_an_error`), unless Q3 keeps it; meanwhile kept in tests/load.rs on the real hosts (two explicit layers, no variable asked)
- [x] C: src/toml.rs hand driver (a `Pump` over the test `vocab!`, each yield answered from canned env values, metas, canonical paths and file bytes, recording the yields) and the seven `toml::load` rows: rc over platform, one canonical path one layer, first run missing at the platform path with HOME then XDG_CONFIG_HOME asked, no HOME no default path, explicit path wins with no `EnvGet`, marked fields expanded from only the names missed, merged layers expanded
- [x] C: new `toml::load` unit tests for uncovered branches: an `EnvGet` answered `Err(EnvGetError::NotUnicode)` taken as unset (src/toml.rs 394), a later layer failing to read or not UTF-8 skipped (src/toml.rs 369-378)
- [x] C: src/secret.rs hand driver (a `Pump` over `ProcessExec`, each yield answered with a canned `ProcessOutput`, recording each `ProcessCommand`) and the seven rows: failure reasons never holding stdout, spawn failure reason, first line and empty stdin, literal with no yield, resolver runs each command once, failure not kept, inserted value with no yield
- [x] C: src/notify.rs hand driver (a `Pump` over `NotifySend`) and the three rows: rendered params yielded and `Ok` returned, `Unavailable` returned as answered, `sound_name` carried
- [x] Fakes removed: tests/notify.rs and tests/secret.rs deleted with `NotifyScripted` (49 lines) and `ProcessScripted` (55 lines); tests/load.rs loses `EnvScripted` (48 lines) and the moved rows, its catalogue becoming `fs: io_fs_std; env: io_env_std` for the two I rows (and the D and `Send` rows held by Q3 and Q4); `io-env-std` added to dev-dependencies
- [ ] Seam removed (left for the owner, 2026-12-14): src/lib.rs 76-77, the `test` arm of `#[cfg(any(test, feature = "net"))] extern crate std;`; tests build with no features, default features and all features
- [ ] Seam per Q1: src/sample.rs 1-178 kept, copied into consumers, or moved out
- [x] Gap 1: tests/secret.rs on io-process-std (unix): shell line with two CRLF lines, exit status with and without stderr, killed by a signal, missing program, through `Secret::resolve` and `SecretResolver::resolve`; done 2026-12-14 in tests/secret.rs (io-process-std as a dev-dependency, 7 unix tests: first of CRLF lines, no input read, stderr as the reason and stdout never in the error, exit status 7 alone, killed by a signal, missing program, a resolver running one command once counted in a temporary file)
- [ ] Gap 2 per Q5: tests/load.rs real-environment defaults and expansion in a child process with `Command::env` (HOME, XDG_CONFIG_HOME, a marked variable, a non-Unicode value)
- [ ] Gap 3 per Q6: `Notification::send` against a real notification daemon on a private session bus, here or in the notify hosts, with its CI job if feasible
- [x] Gate: `nix develop --command cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features` and `cargo test` with per-binary counts before and after (every moved or deleted test accounted for), `cargo deny check`, `sh cairn/verify.sh` conformant
- [x] Spec fold: cairn/spec/ gains nothing unless a requirement moves (tests only); state so in the log
- [x] Log entry cairn/log/2026-12-14-two-level-tests.md
- [ ] Status landed and change archived under cairn/changes/archive/two-level-tests once Q1, Q3, Q4, Q5, Q6 and the `test` arm are ruled (the change stays `active`)
