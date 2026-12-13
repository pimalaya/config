---
cairn: spec
capability: secret
status: current
---

# Secrets

The `secret` module reads a `Secret`, a literal read from the configuration or a command whose standard output holds the value, and resolves it through io-process's `ProcessExec`; `SecretResolver` runs each command once and answers every worker without I/O.

### Requirement: The secret command's input is the host's
`Secret::resolve` SHALL yield one `ProcessExec` asking the command's argv (`CommandConfig::argv`) with no input, leaving the input to the host: the process host (io-process-std) lends the terminal to a command given no input when there is one and its `terminal` option is set, so a command prompting for a password can ask for it, and a null input otherwise, so input piped to the application never reaches the command. The first line of the command's standard output, its line break trimmed, SHALL be the value. A literal SHALL resolve to itself, nothing yielded.

#### Scenario: A prompting command under a terminal
- **GIVEN** a secret command asking for a password on its terminal, such as `systemd-ask-password`, and an application whose process module lends the terminal
- **WHEN** it is resolved by an application whose standard input is a terminal
- **THEN** the prompt reads from that terminal, and the typed value is the secret

#### Scenario: Piped input
- **GIVEN** an application reading a message or a JSON-RPC stream on its standard input from a pipe
- **WHEN** a secret command is resolved
- **THEN** the command reads an empty standard input, and the piped bytes stay with the application

### Requirement: A failing secret command never reports its standard output
A secret command exiting with a status other than zero SHALL fail with its trimmed standard error, or, when it wrote none, with "{program} failed with exit status: {code}"; one ended by a signal with "{program} ended by a signal"; one that cannot start with the reason the host gives. Its standard output, where the secret comes out, SHALL NOT reach the error, its `Display` nor its `Debug`, even when the command printed the secret before failing. The error SHALL end with ", run `{command}` yourself to see why", the command as configured: a shell line as written, a program and its arguments joined by spaces, each quoted for a POSIX shell when it needs to be. It SHALL name nothing else of the run, no output and no environment.

This is how a helper of the family reports a failure to an app resolving it (finding COH-1, ruled 2026-11-18): a family program prints its failure on standard output, which the error never reads, so the user runs the command to read it. Standard error stays for logs, moving failures there having broken callers before (vim among them); standard output holds the result or the failure, family-wide; and no environment variable or configuration option tells a helper it runs as a secret command.

#### Scenario: A hook failing after the lookup
- **GIVEN** the secret command `pass show mail && notify-send ok`, whose lookup prints the password and whose hook then fails, writing nothing on standard error
- **WHEN** it is resolved
- **THEN** the error names `/bin/sh` and its exit status, and holds no part of the password, then ends with ", run `pass show mail && notify-send ok` yourself to see why"

#### Scenario: A token helper failing on its standard output
- **GIVEN** the secret command `ortie token show`, no token stored, ortie printing its failure on standard output and nothing on standard error
- **WHEN** it is resolved
- **THEN** the error reads "Secret command error: /bin/sh failed with exit status: 1, run `ortie token show` yourself to see why"

### Requirement: A resolver runs each command once
`SecretResolver::resolve` SHALL run a command it neither ran nor was handed, keep its value, and answer that value for every later secret naming the same command, `CommandConfig`'s own equality, which never crosses the two shapes. A failed command SHALL keep nothing. `SecretResolver::insert` SHALL keep a value resolved elsewhere, which `resolve` then answers without running the command.

#### Scenario: Two backends naming one entry
- **GIVEN** an account whose IMAP and SMTP passwords are both `command = "pass show mail"`
- **WHEN** both are resolved through one resolver
- **THEN** `pass show mail` runs once

### Requirement: A resolver filled once answers every worker
`SecretResolver::get` SHALL answer a literal `Secret` with its value and a command with the value the resolver ran or was handed, `None` otherwise, with no I/O, so that a resolver filled before any session is shared read-only (`Arc`) by every worker, none of them running a secret command.

### Requirement: A refused secret never echoes its value
`Secret` SHALL deserialize from a table holding one key: `raw`, a string, the literal value, or `command`, `cmd` its alias, a command. A value of another type where the table belongs, a bare string, a number or a boolean among them, SHALL be refused with "a secret is a table: `raw` for a literal value, `command` for a command printing it", an empty table likewise; a `raw` holding no string with "a secret's `raw` is a string"; another key with "unknown variant `{key}`, expected `raw` or `command`"; both keys with "a secret holds one of `raw` or `command`, not both". No refusal SHALL hold the value written.

#### Scenario: A literal written without `raw`
- **GIVEN** `password = "hunter2"`
- **WHEN** it is read as a `Secret`
- **THEN** reading fails with "a secret is a table: `raw` for a literal value, `command` for a command printing it", which holds no part of `hunter2`
