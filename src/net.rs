//! The family's network tables.
//!
//! An account takes a [`TlsConfig`] at `tls` and a [`ProxyConfig`] at
//! `proxy`, and each of its network backends at `<backend>.tls` and
//! `<backend>.proxy`, the backend's TLS table taking from the account's
//! what it leaves unset ([`TlsConfig::inherit`]), its proxy table
//! replacing the account's whole. The tables need no network crate, so a
//! build with no network backend reads and refuses them as one with.
//!
//! Both tables refuse a key they do not read, at every level, through
//! serde's `deny_unknown_fields` alone. Paths are expanded as
//! [`shell::expanded`](crate::shell::expanded) says.
//!
//! [`view`] (`net-std` feature) projects one backend's tables onto the
//! net view of io-net-std.

#[cfg(feature = "net-std")]
pub mod view;

use alloc::string::String;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::secret::Secret;

/// The TLS table.
///
/// Each key is optional: the build's first provider, the platform's trust
/// store, no client certificate.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct TlsConfig {
    /// The TLS implementation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<TlsProviderConfig>,
    /// The options read under rustls only.
    #[serde(default, skip_serializing_if = "RustlsConfig::is_empty")]
    pub rustls: RustlsConfig,
    /// A PEM certificate trusted beside the platform's.
    #[serde(
        default,
        deserialize_with = "crate::shell::expanded_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cert: Option<PathBuf>,
    /// A client certificate, presented when the server asks for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<TlsClientConfig>,
}

impl TlsConfig {
    /// Takes from `account` each field this table leaves unset, `client`
    /// as one so a certificate is never paired with another table's key.
    pub fn inherit(&mut self, account: &TlsConfig) {
        if self.provider.is_none() {
            self.provider.clone_from(&account.provider);
        }

        if self.rustls.crypto.is_none() {
            self.rustls.crypto.clone_from(&account.rustls.crypto);
        }

        if self.cert.is_none() {
            self.cert.clone_from(&account.cert);
        }

        if self.client.is_none() {
            self.client.clone_from(&account.client);
        }
    }
}

/// A client certificate and its private key, both PEM.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct TlsClientConfig {
    /// The certificate, optionally followed by its intermediates.
    #[serde(deserialize_with = "crate::shell::expanded")]
    pub cert: PathBuf,
    /// The private key, PKCS#8 under native-tls.
    #[serde(deserialize_with = "crate::shell::expanded")]
    pub key: PathBuf,
}

/// A TLS implementation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TlsProviderConfig {
    /// The pure-Rust rustls stack.
    Rustls,
    /// The platform's own TLS stack.
    NativeTls,
}

/// The `rustls` table.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct RustlsConfig {
    /// The cryptographic provider rustls runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crypto: Option<RustlsCryptoConfig>,
}

impl RustlsConfig {
    /// Whether the table sets nothing.
    fn is_empty(&self) -> bool {
        self.crypto.is_none()
    }
}

/// A rustls crypto provider.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RustlsCryptoConfig {
    /// aws-lc-rs.
    Aws,
    /// ring.
    Ring,
}

/// The proxy table.
///
/// `url` is a `socks5://`, `socks5h://`, `socks://` or `http://` proxy
/// URL. Its user info authenticates too, but `username` and `password`
/// keep the secret out of the URL, and replace it. The URL and the
/// credentials are checked when projected, by the `net-std` feature's
/// `ProxyConfig::to_net_proxy`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ProxyConfig {
    /// The proxy URL.
    pub url: String,
    /// The proxy username, required by `password`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// The proxy password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<Secret>,
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::net::TlsConfig;

    #[test]
    fn a_backend_table_takes_what_it_leaves_unset_from_the_accounts() {
        let account: TlsConfig = toml::from_str(
            "provider = \"native-tls\"\ncert = \"/ca.pem\"\nclient = { cert = \"/me.pem\", key = \"/me.key\" }",
        )
        .unwrap();

        let mut imap: TlsConfig =
            toml::from_str("cert = \"/imap.pem\"\nrustls.crypto = \"ring\"").unwrap();
        imap.inherit(&account);

        assert_eq!(imap.cert, Some(PathBuf::from("/imap.pem")));
        assert_eq!(imap.client, account.client);
        assert_eq!(imap.provider, account.provider);
    }

    #[test]
    fn an_unknown_tls_key_is_refused_by_serde() {
        let err = toml::from_str::<TlsConfig>("rustls.cypto = \"ring\"").unwrap_err();
        assert_eq!(err.message(), "unknown field `cypto`, expected `crypto`");

        let err = toml::from_str::<TlsConfig>("client.cert = \"/me.pem\"").unwrap_err();
        assert_eq!(err.message(), "missing field `key`");

        let written = "provider = \"rustls\"\ncert = \"/ca.pem\"\n\n[rustls]\ncrypto = \"aws\"\n";
        let tls: TlsConfig = toml::from_str(written).unwrap();
        assert_eq!(toml::to_string(&tls).unwrap(), written);
    }
}
