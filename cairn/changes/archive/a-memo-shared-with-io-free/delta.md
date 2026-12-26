---
cairn: delta
change: a-memo-shared-with-io-free
---

## ADDED Requirements

### Requirement: A command's argv is what it runs

`CommandConfig::argv` SHALL give the program then the arguments `to_command` runs, the platform shell and its flag first for a shell line.

#### Scenario: A shell line
- GIVEN the shell line `pass show work | head -1` on Unix
- WHEN its argv is read
- THEN it is `/bin/sh`, `-c` and the line

### Requirement: A resolver takes values resolved elsewhere

`SecretResolver::insert` SHALL keep a value for a command, and `SecretResolver::resolve` SHALL return it without spawning the command; `SecretResolver::get` SHALL give a command's value when the resolver holds one.

#### Scenario: A value handed over
- GIVEN a resolver handed the value of a command
- WHEN a field naming that command is resolved
- THEN the value comes back and nothing is spawned
