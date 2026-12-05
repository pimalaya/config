---
cairn: change
id: a-memo-shared-with-io-free
status: active
created: 2026-12-05
---

# A memo shared with io-free

## Why

io-pim's capability-catalogue trial resolves a backend's secret inside I/O-free, through a program run the host answers, with a memo of its own. Himalaya's other backends still resolve through `SecretResolver`, and its spec spawns a credential command once per run however many blocks name it. The two memos need to hand values to each other, and the I/O-free side needs the argv a configured command runs.

## What

- `CommandConfig::argv`: the program then its arguments `to_command` runs, the platform shell first for a shell line.
- `SecretResolver::get` and `SecretResolver::insert`: read a command's value, and hand it one resolved elsewhere, so that no field naming it spawns it again.

Additions only: a minor release.
