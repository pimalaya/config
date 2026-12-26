---
cairn: change
id: two-level-tests
status: active
created: 2026-12-14
---

# Two test levels

## Why

GUIDELINES tests-002 (ruled 2026-12-14) and the owner's rulings 1 to 9 in io-free cairn/changes/family-two-level-tests: unit tests live in src/, touch no network and drive a coroutine by hand; integration tests live in tests/ and run the public API against real implementations (the OS, a container, a test account); a module standing in for a host inside an `app!` catalogue is a fake; production files hold no test code. pimalaya-config is a library, so ruling 5 (helpers copied per test module) and ruling 6 (O rows) do not apply; Q6 would apply to hand-driver tests in tests/, and there are none.

Today the crate has 55 unit tests in src/, all pure (serde shapes, expansion, merging, account choice, rendering, projections), and 24 tests in tests/ (load.rs, notify.rs, secret.rs), every one of which runs its coroutine on an `app!` catalogue holding a hand-written module standing in for a host: `EnvScripted` for io-env-std, `NotifyScripted` for the notify hosts, `ProcessScripted` for io-process-std. None of the three coroutines (`toml::load`, `Secret::resolve` and `SecretResolver::resolve`, `Notification::send`) has a hand-driven unit test in src/, and none runs end to end on a real host.

Read at 400d804, branch coroutine-v2, working tree clean. No earlier inventory exists for this repository.

## Counts

Tests per location before (all features; default features drop src/net.rs 2, src/net/view.rs 5 and src/sample.rs 8, leaving 40 in src/):

| Location | Tests |
| --- | --- |
| src/ (unit, all pure) | 55 |
| tests/load.rs | 12 |
| tests/notify.rs | 3 |
| tests/secret.rs | 9 |
| Total | 79 |

Category by location (pure unit tests in src/ only counted):

| Cat | src/ | tests/load.rs | tests/notify.rs | tests/secret.rs | Total |
| --- | --- | --- | --- | --- | --- |
| pure unit | 55 | 0 | 0 | 0 | 55 |
| D | 0 | 1 | 0 | 0 | 1 |
| U | 0 | 2 | 0 | 2 | 4 |
| H | 0 | 0 | 0 | 0 | 0 |
| F | 0 | 0 | 0 | 0 | 0 |
| C | 0 | 7 | 3 | 7 | 17 |
| O | n/a | n/a | n/a | n/a | n/a |
| P | 0 | 0 | 0 | 0 | 0 |
| G | 0 | 0 | 0 | 0 | 0 |
| I | 0 | 2 | 0 | 0 | 2 |
| K | 0 | 0 | 0 | 0 | 0 |
| Total | 55 | 12 | 3 | 9 | 79 |

- D 1: a merge error seen through `toml::load`, covered by src/toml.rs `incompatible_types_are_an_error`.
- U 4: a parse error's position and redaction (pure `Document::new` then `Document::deserialize`), the resolver's read-only sharing (`SecretResolver::get`), and two compile-time `Send` checks.
- H 0: no test in tests/ drives a coroutine by hand; Q6 has nothing to decide here.
- F 0 as a category: every fake-module test has a coroutine as its target, so it is a C row; the three fake modules are listed below.
- C 17: hand-driven unit tests of `toml::load` (7), `Notification::send` (3), `Secret::resolve` and `SecretResolver::resolve` (7), each in the closing `mod tests` of its file.
- O: not applicable (library).
- P 0: the one host failure policy in sight (no notification service answers `Unavailable`) lives in the notify hosts, not here; `Notification::send` returns the host's answer.
- G 0: no test installs a global allocator or a logger, and none mutates the process environment.
- I 2: `toml::load` reading explicit paths in a temporary directory through io-fs-std, which ask no variable, so they run unchanged once the fake env module is replaced by io-env-std.

## Tests

Pure unit tests in src/ (55): src/command.rs 7, src/duration.rs 4, src/duration/option.rs 2, src/net.rs 2, src/net/view.rs 5, src/notify.rs 11, src/sample.rs 8, src/secret.rs 2, src/shell.rs 3, src/toml.rs 11. None runs a command, reads a file or the environment, or uses a test-only seam: they parse TOML strings, call `expand`, `merge`, `take_account`, `render`, `check`, `argv`, `inherit`, `to_net_proxy`, `profile_view` and `variants`. `NetProxy::System` in src/net/view.rs is a value, the environment is never read.

### tests/load.rs

Today: `app!` catalogue `fs: io_fs_std` (real filesystem, `Home` tempdir fixture, lines 129-165) and `env: env` (fake `EnvScripted`, lines 20-67, recording each name asked). Every test drives `toml::load`.

| Test | Today | Cat | Target |
| --- | --- | --- | --- |
| `the_rc_file_layers_over_the_platform_one` (183) | io-fs-std tempdir + fake env | C | `toml::load` by hand: `EnvGet` HOME and XDG_CONFIG_HOME, both defaults canonicalized to distinct paths, both read, the rc layer merged over the platform one |
| `a_file_named_twice_is_one_layer` (206) | io-fs-std tempdir + fake env, a symlink | C | `toml::load` by hand: XDG_CONFIG_HOME unset, `FsPathCanonicalize` answering one path for both defaults, one `FsFileRead`; the symlink resolution itself is io-fs-std's |
| `a_first_run_is_a_configuration_missing_at_the_platform_path` (228) | io-fs-std tempdir + fake env | C | `toml::load` by hand: both canonicalizations `NotFound`, `LoadError::Missing` at the first default, the yields asked being `EnvGet` HOME then XDG_CONFIG_HOME |
| `no_home_is_no_default_path` (247) | io-fs-std + fake env (empty) | C | `toml::load` by hand: every `EnvGet` answered `None`, `LoadError::NoDefaultPath` |
| `an_explicit_path_wins_over_both_defaults` (258) | io-fs-std tempdir + fake env | C | `toml::load` by hand: first explicit path `FsPathMeta` `NotFound` gives `Missing` with no `EnvGet` yielded; a missing second layer is skipped |
| `a_first_layer_that_cannot_be_read_fails_naming_it` (278) | io-fs-std tempdir + fake env (never asked) | I | OS: reading a directory fails with a non-`NotFound` `FsError`, a non-UTF-8 file is `LoadError::Utf8`; catalogue becomes `fs: io_fs_std; env: io_env_std` |
| `a_marked_field_is_expanded_from_the_environment_read` (302) | io-fs-std tempdir + fake env | C | `toml::load` by hand: `EnvGet` asked only for the names the marked fields miss (DIR, EMPTY, HOME, UNSET), a `$` in a secret never looked up |
| `merged_layers_are_expanded_too` (344) | io-fs-std tempdir + fake env | C | `toml::load` by hand: two explicit layers, expansion applied to the merged value |
| `a_parse_error_shows_its_position_never_its_line` (357) | io-fs-std tempdir + fake env | U | pure `Document::new` then `Document::deserialize` in src/toml.rs: one layer keeps its path and line, a merged document has neither, no value echoed |
| `layers_of_different_types_at_one_key_are_refused` (421) | io-fs-std tempdir + fake env | D | src/toml.rs `incompatible_types_are_an_error` (same message shape; `Document::new` propagates it with `?`) |
| `the_loader_is_send` (437) | compile time, fake catalogue's `AppVocab` | U | `Send` of the `toml::load` future over a vocabulary declared with `vocab!` in the src/toml.rs test module (Q4) |
| `an_explicit_path_not_utf8_is_read_exactly` (451) | io-fs-std tempdir + fake env (never asked) | I | OS: a non-UTF-8 path read exactly through `fs_path_from_std`, its lossy text missing; catalogue becomes `fs: io_fs_std; env: io_env_std` |

### tests/notify.rs

Today: `app!` catalogue `notify: notify` (fake `NotifyScripted`, lines 11-59, recording each `NotifySendParams`, answering `Ok` or `Unavailable` from its view).

| Test | Today | Cat | Target |
| --- | --- | --- | --- |
| `a_rendered_template_is_sent_through_the_notify_module` (66) | fake `NotifyScripted` | C | `Notification::send` by hand: one `NotifySend` yield carrying the rendered summary and body, `Ok(())` answered, `Ok` returned |
| `no_notification_service_is_the_hosts_answer` (92) | fake `NotifyScripted` | C | `Notification::send` by hand: `Err(NotifySendError::Unavailable)` answered is returned as is |
| `a_sound_name_is_sent_with_the_notification` (110) | fake `NotifyScripted` | C | `Notification::send` by hand: the yielded params hold `sound_name` (may merge with the first row) |

### tests/secret.rs

Today: `app!` catalogue `process: process` (fake `ProcessScripted`, lines 17-71, answering each argv from a map, any other as a spawn failure with status `None` and a stderr text) and canned-output builders `shell`, `output`, `script` (lines 77-92).

| Test | Today | Cat | Target |
| --- | --- | --- | --- |
| `a_failed_helper_never_exposes_its_stdout` (95) | fake `ProcessScripted` | C | `Secret::resolve` by hand: `ProcessOutput` with status 7 and stderr, status 7 silent, status `None`, each reason as written, stdout never in the error |
| `a_command_that_cannot_start_reports_why` (144) | fake `ProcessScripted` | C | `Secret::resolve` by hand: status `None` with stderr gives the stderr as reason |
| `a_successful_helper_returns_its_first_line_and_reads_no_input` (165) | fake `ProcessScripted` | C | `Secret::resolve` by hand: the yielded `ProcessCommand` has the argv and an empty stdin, the first line with CRLF trimmed returned |
| `a_literal_runs_nothing` (182) | fake `ProcessScripted` | C | `Secret::resolve` by hand: `Secret::Raw` completes at the first resume with no yield |
| `a_resolver_runs_each_command_once` (196) | fake `ProcessScripted` | C | `SecretResolver::resolve` by hand: five resolutions, three `ProcessExec` yields, the shell line and its argv spelling two commands |
| `a_failed_command_is_not_kept` (228) | fake `ProcessScripted` | C | `SecretResolver::resolve` by hand: a failure yields again next time, `get` stays `None` |
| `a_filled_resolver_is_shared_by_every_worker` (245) | fake `ProcessScripted`, threads | U | pure `SecretResolver::insert` then `get` from two threads behind an `Arc` (the fill by `resolve` is the row above); `extern crate std;` inside the src/secret.rs test module for `thread` |
| `a_value_handed_to_the_resolver_runs_nothing` (280) | fake `ProcessScripted` | C | `SecretResolver::resolve` by hand after `insert`: completes with no yield |
| `the_resolution_is_send` (299) | compile time, fake catalogue's `AppVocab` | U | `Send` of both resolve futures over `ProcessExec` as the vocabulary (a request is a vocabulary in io-free) |

Uncovered coroutine branches to add as new hand-driven unit tests while rewriting (not rows):

- src/toml.rs 394: an `EnvGet` answered `Err(EnvGetError::NotUnicode)` is taken as unset (`.ok().flatten()`); no test answers an error today, the fake only answers `Ok`.
- src/toml.rs 369-378: a later layer that fails to read, or is not UTF-8, is skipped; only the missing case is covered.

## Test-only code in production files

| File | Lines | Count | What removing it needs |
| --- | --- | --- | --- |
| src/lib.rs | 76-77 | 1 item (2 lines) | `#[cfg(any(test, feature = "net"))] extern crate std;`: drop the `test` arm. No src/ test module uses `std::` outside the `net` modules today; the moved `a_filled_resolver_is_shared_by_every_worker` declares `extern crate std;` inside src/secret.rs `mod tests`. Check every feature set builds its tests |
| src/sample.rs | 1-178 | 1 module (178 lines, feature `sample`) | Not a `cfg(test)` seam: a fixture builder published for consumers' dev-dependencies (mml uses it, Ortie's helper was lifted into it, change sample-variants). Q1 |

Total: 2 lines certain, plus 178 lines pending Q1.

No test-only constructor, variant or constant: `SecretResolver::insert` is production API (a value resolved elsewhere), and the `PartialEq` derives on errors are ordinary derives.

## Fakes in tests/

| File | Lines | Stands in for | Fate |
| --- | --- | --- | --- |
| tests/load.rs | 20-67 (48), `app!` 69-72 | io-env-std (`EnvHostStd`) | Deleted: seven rows become hand-driven `toml::load` tests in src/toml.rs; the two I rows name `env: io_env_std` |
| tests/notify.rs | 11-59 (49), `app!` 61-63 | io-notify-dbus, io-notify-zbus, io-notify-rust | Deleted with the file: three rows become hand-driven `Notification::send` tests in src/notify.rs |
| tests/secret.rs | 17-71 (55), `app!` 73-75, builders 77-92 (16) | io-process-std (`ProcessHostStd`) | Deleted with the file: rows move to src/secret.rs; the `output` builder becomes the hand driver's canned reply there |

Total: 152 lines of fake modules, 16 lines of builders.

## Integration gaps

1. `Secret::resolve` and `SecretResolver::resolve` on io-process-std running real programs (unix): a shell line through /bin/sh printing two lines with CRLF, an exit status with and without stderr, a program killed by a signal, a missing program. io-process-std's tests/process.rs covers the host's own output shapes; nothing checks that the shapes `Secret::resolve` reads are the ones the real host gives. OS only, CI-feasible (new dev-dependency on io-process-std).
2. `toml::load` on io-fs-std and io-env-std reading the real environment: HOME and XDG_CONFIG_HOME defaults, a marked field expanded from a real variable, a variable set to a non-Unicode value taken as unset. Setting variables in the test process is process-global (and `unsafe` in edition 2024); the io-notify-dbus tests/notify.rs pattern runs the test again in a child process whose environment is set by `Command::env`, which keeps the parent untouched. OS only, CI-feasible (new dev-dependency on io-env-std). Q5.
3. `Notification::send` on io-notify-dbus or io-notify-zbus against a real freedesktop Notifications daemon on a private session bus (`dbus-run-session` with a headless daemon, such as dunst under Xvfb, in a container). io-notify-dbus only tests the no-bus path today. Whether this belongs here or in the notify hosts, and whether CI can run it, is Q6. io-notify-rust (macOS and Windows notification centres) has no CI-able real peer.
4. Out of scope here: the `proxy` and `tls` projections in src/net/view.rs are pure; connecting through a projected proxy belongs to io-net-std and io-socks (3proxy container).

## Questions for the owner

1. src/sample.rs (178 lines, feature `sample`) is a fixture builder in production code, published for consumers' tests (mml today). Does tests-002's "no fixture builder" reach a library feature whose product is test support for its consumers? Keep it (it is the consumers' API, not config's own seam), copy it into each consumer's tests (ruling 5, the duplication sample-variants removed), or move it out of the crate?
2. The C rows go to src/ as unit tests, each file's `mod tests` writing its own small driver (`Pump` resumed, each yield answered in process): src/toml.rs over a `vocab!` of `EnvGet`, `FsPathMeta`, `FsPathCanonicalize`, `FsFileRead`; src/secret.rs over `ProcessExec`; src/notify.rs over `NotifySend`. A driver shared across modules would be a `cfg(test)` module outside the test modules, so each file keeps its own. Confirmed?
3. `layers_of_different_types_at_one_key_are_refused` as D: the `?` from `Document::new` is the only part not covered by `incompatible_types_are_an_error`. Delete, or keep one merged-layer error in the `toml::load` hand-driven tests?
4. The two `Send` checks: as U in src/ over a `vocab!` declared in the test module (proposed), or kept in tests/ on a catalogue of real hosts (`fs: io_fs_std; env: io_env_std; process: io_process_std`) where `app_async!` users really meet them?
5. Gap 2: is a child process re-running the test with `Command::env` acceptable for real-environment `toml::load` tests, as io-notify-dbus does? The alternative is to cover only explicit paths (no variable asked) at the integration level and leave the defaults to the hand-driven tests.
6. Gap 3: does a real-daemon notification test belong in pimalaya-config (whose `send` maps three fields) or in io-notify-dbus and io-notify-zbus, and can CI run a session bus with a headless notification daemon (Xvfb plus dunst, or another daemon in a container)?
7. Gaps 1 to 3 add dev-dependencies on host crates (io-process-std, io-env-std, and a notify host with its libdbus or zbus build). Acceptable for a `no_std` library whose dev-dependencies already include io-fs-std?
