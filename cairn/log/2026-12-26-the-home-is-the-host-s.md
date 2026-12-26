---
cairn: log
change: the-home-is-the-host-s
landed: 2026-12-26
---

# The home is the host's

The audit before the merge ran each application with no `HOME`, as a system service does: `~/mail` stayed as written, so a store was created in a directory named `~`, and the default configuration was not found, where the releases asked the system. The loader now asks io-env's `EnvHomeGet`; `$HOME` in a value is still the variable.

Capabilities touched: shell, toml.
