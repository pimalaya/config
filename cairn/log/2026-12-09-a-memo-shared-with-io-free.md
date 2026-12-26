---
cairn: log
change: a-memo-shared-with-io-free
landed: 2026-12-09
---

# A memo shared with io-free

`CommandConfig::argv` and `SecretResolver::get` and `insert`, added on `coroutine-v2` on 2026-12-05 for io-pim's trial, folded on 2026-12-09 together with the-app-catalogue, which reshaped `get` to take a `Secret`.

- cairn/spec/command.md: *A command's argv is what it runs* added.
- cairn/spec/secret.md: *A resolver runs each command once* added, holding `insert`; `get` landed as *A resolver filled once answers every worker* (the-app-catalogue).

Capabilities moved: command, secret.
