---
cairn: spec
capability: net
status: current
---

# Network tables

The `net` feature reads the family's `tls` and `proxy` tables and projects them onto the net module's view of io-free-hosts (`NetProfileView`), one profile per network backend.

### Requirement: Every binary spells its TLS table alike
A binary reaching a server over TLS SHALL read a `tls` table spelled with these keys, each optional: `provider`, `rustls` or `native-tls`, the build's first when unset; `rustls.crypto`, `aws` or `ring`, the build's first when unset; `cert`, the path of a PEM certificate trusted beside the platform's; `client.cert` and `client.key`, the paths of a PEM client certificate and of its PEM private key (PKCS#8 under native-tls), both required once `client` is given. Paths SHALL be marked for shell expansion. `net::TlsConfig` is that table: a binary reading no extra key SHALL take it as is, and one reading more keys MAY write its own type, but SHALL NOT rename, move or retype these. An account SHALL take the table at `tls` and each of its network backends at `<backend>.tls`, the backend's table taking from the account's, field by field (`TlsConfig::inherit`), each of `provider`, `rustls.crypto`, `cert` and `client` it leaves unset, `client` as one so a certificate is never paired with another table's key. A key the table does not read SHALL be refused by serde's `deny_unknown_fields` alone, at every level of the table, never by name.

#### Scenario: A backend table over the account's
- **GIVEN** an account holding `tls.provider = "native-tls"` and `tls.cert = "~/ca.pem"`, and its `imap.tls.cert = "~/imap.pem"`
- **WHEN** the IMAP connection is configured
- **THEN** it runs native-tls trusting the home directory's `imap.pem`, and every other network backend of the account native-tls trusting `ca.pem`

#### Scenario: A misspelled key
- **GIVEN** an account holding `tls.rustls.cypto = "ring"`
- **WHEN** the configuration is loaded
- **THEN** loading fails with serde's "unknown field `cypto`, expected `crypto`"

### Requirement: The proxy table
`net::ProxyConfig` SHALL read `url`, a `socks5://`, `socks5h://`, `socks://` or `http://` proxy URL, and optional `username` and `password`, a `Secret`, refusing any other key through `deny_unknown_fields`. A backend's `proxy` table SHALL replace the account's whole.

### Requirement: The tables project onto the net view
`From<&TlsConfig> for Tls` SHALL give each key to its io-free-hosts setting. `ProxyConfig::to_net_proxy` SHALL parse the URL with `NetProxy::from_url` (an `https://` proxy refused), its credentials replaced by `username` and `password` when given, the password taken from the `SecretResolver` without I/O: a command it did not resolve SHALL fail with `PasswordUnresolved`. Credentials that could never authenticate SHALL be refused without being shown: a password without a username, SOCKS5 ones outside 1 to 255 octets (a missing password included), an HTTP username holding a colon. `net::profile_view` SHALL give a backend's `NetProfileView`, an absent proxy table reading the environment's proxy at each connection (`NetProxy::System`).

#### Scenario: A proxy password from a command
- **GIVEN** `proxy = { url = "socks5://proxy.corp", username = "alice", password.command = "pass show proxy" }`
- **WHEN** the profile is projected with a resolver that resolved `pass show proxy` before
- **THEN** the profile's proxy is SOCKS5 with `alice` and that password, and nothing is run
