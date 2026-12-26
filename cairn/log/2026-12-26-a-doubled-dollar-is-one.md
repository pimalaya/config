---
cairn: log
change: a-doubled-dollar-is-one
landed: 2026-12-26
---

# A doubled dollar is one

The audit before the merge compared a thousand expansions with the releases: `$$`, which shellexpand reads as an escaped `$`, came out doubled, so a username written `DOMAIN$$user` changed. It is read as before.

Capabilities touched: shell.
