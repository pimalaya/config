//! The projection of the network tables onto the net view of io-net-std.
//!
//! [`profile_view`] projects one backend's tables onto the
//! `NetProfileView` its net module connects with: an application builds
//! its `NetView` from one profile per backend, and shares it with the net
//! module as an `Arc<NetView>`.

use core::{error::Error, fmt, ops::RangeInclusive};

use io_net_std::{
    proxy::{NetProxy, NetProxyCredentials, NetProxyError},
    tls::{Rustls, RustlsCrypto, Tls, TlsClient, TlsProvider, TlsServer},
    view::NetProfileView,
};
use secrecy::{ExposeSecret, SecretString};

use crate::{
    net::{ProxyConfig, RustlsCryptoConfig, TlsConfig, TlsProviderConfig},
    secret::SecretResolver,
};

/// The length range of a SOCKS5 username and password, in octets.
///
/// Refs: <https://datatracker.ietf.org/doc/html/rfc1929#section-2>
const SOCKS5_CREDENTIAL_LEN: RangeInclusive<usize> = 1..=255;

/// Why a proxy table cannot be projected. No variant holds a credential.
#[derive(Clone, Debug)]
pub enum ProxyConfigError {
    /// The URL names no proxy.
    Url(NetProxyError),
    /// A password is given without a username.
    PasswordWithoutUsername,
    /// The password is a command no one resolved before.
    PasswordUnresolved,
    /// The SOCKS5 username is outside 1 to 255 octets.
    Socks5Username,
    /// The SOCKS5 password is outside 1 to 255 octets, or missing.
    Socks5Password,
    /// The HTTP username holds a colon.
    HttpUsername,
}

impl fmt::Display for ProxyConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(_) => f.write_str("Invalid proxy url"),
            Self::PasswordWithoutUsername => f.write_str("Proxy password requires a username"),
            Self::PasswordUnresolved => f.write_str("Proxy password command not resolved"),
            Self::Socks5Username => f.write_str("SOCKS5 proxy username must hold 1 to 255 octets"),
            Self::Socks5Password => f.write_str("SOCKS5 proxy password must hold 1 to 255 octets"),
            Self::HttpUsername => f.write_str(
                "HTTP proxy username holds a colon, which Basic authentication cannot carry",
            ),
        }
    }
}

impl Error for ProxyConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Url(err) => Some(err),
            _ => None,
        }
    }
}

/// The TLS settings of a profile.
impl From<&TlsConfig> for Tls {
    fn from(config: &TlsConfig) -> Self {
        let provider = config.provider.as_ref().map(|provider| match provider {
            TlsProviderConfig::Rustls => TlsProvider::Rustls,
            TlsProviderConfig::NativeTls => TlsProvider::NativeTls,
        });

        let crypto = config.rustls.crypto.as_ref().map(|crypto| match crypto {
            RustlsCryptoConfig::Aws => RustlsCrypto::Aws,
            RustlsCryptoConfig::Ring => RustlsCrypto::Ring,
        });

        let server = config.cert.clone().map(|cert| TlsServer { cert });

        let client = config.client.as_ref().map(|client| TlsClient {
            cert: client.cert.clone(),
            key: client.key.clone(),
        });

        Tls {
            provider,
            rustls: Rustls { crypto },
            server,
            client,
        }
    }
}

impl ProxyConfig {
    /// The proxy the net module connects through, its password taken from
    /// `secrets`, which resolved it before.
    ///
    /// Credentials that could never authenticate are refused, unshown, as
    /// the URL's are: SOCKS5 ones outside 1 to 255 octets (a missing
    /// password included), an HTTP username holding a colon.
    pub fn to_net_proxy(&self, secrets: &SecretResolver) -> Result<NetProxy, ProxyConfigError> {
        let mut proxy = NetProxy::from_url(&self.url).map_err(ProxyConfigError::Url)?;

        let credentials = match (&self.username, &self.password) {
            (None, None) => return Ok(proxy),
            (None, Some(_)) => return Err(ProxyConfigError::PasswordWithoutUsername),
            (Some(user), None) => NetProxyCredentials {
                user: user.clone(),
                pass: SecretString::default(),
            },
            (Some(user), Some(pass)) => NetProxyCredentials {
                user: user.clone(),
                pass: secrets
                    .get(pass)
                    .ok_or(ProxyConfigError::PasswordUnresolved)?,
            },
        };

        match &mut proxy {
            NetProxy::Socks5(server) => {
                if !SOCKS5_CREDENTIAL_LEN.contains(&credentials.user.len()) {
                    return Err(ProxyConfigError::Socks5Username);
                }

                if !SOCKS5_CREDENTIAL_LEN.contains(&credentials.pass.expose_secret().len()) {
                    return Err(ProxyConfigError::Socks5Password);
                }

                server.credentials = Some(credentials);
            }
            NetProxy::Http(server) => {
                if credentials.user.contains(':') {
                    return Err(ProxyConfigError::HttpUsername);
                }

                server.credentials = Some(credentials);
            }
            NetProxy::None | NetProxy::System => {}
        }

        Ok(proxy)
    }
}

/// Projects a backend's TLS and proxy tables onto the settings of its net
/// profile, an absent proxy table reading the environment's proxy at each
/// connection.
pub fn profile_view(
    tls: &TlsConfig,
    proxy: Option<&ProxyConfig>,
    secrets: &SecretResolver,
) -> Result<NetProfileView, ProxyConfigError> {
    let proxy = match proxy {
        Some(proxy) => proxy.to_net_proxy(secrets)?,
        None => NetProxy::System,
    };

    let tls = Tls::from(tls);
    Ok(NetProfileView {
        tls,
        proxy,
        ..NetProfileView::default()
    })
}

#[cfg(test)]
mod tests {
    use alloc::{
        borrow::ToOwned,
        format,
        string::{String, ToString},
    };
    use std::path::PathBuf;

    use io_net_std::{proxy::NetProxy, tls::TlsProvider};
    use secrecy::{ExposeSecret, SecretString};

    use crate::{
        command::CommandConfig,
        net::{
            ProxyConfig, TlsConfig,
            view::{ProxyConfigError, profile_view},
        },
        secret::{Secret, SecretResolver},
    };

    /// The proxy `url` projects onto with `username` and `password`.
    fn project(
        url: &str,
        username: Option<&str>,
        password: Option<&str>,
    ) -> Result<NetProxy, ProxyConfigError> {
        let config = ProxyConfig {
            url: url.to_owned(),
            username: username.map(str::to_owned),
            password: password.map(|pass| Secret::Raw(SecretString::from(pass.to_owned()))),
        };

        config.to_net_proxy(&SecretResolver::new())
    }

    #[test]
    fn an_https_proxy_is_refused() {
        let err = project("https://proxy.example.com:3128", None, None).unwrap_err();
        let source = core::error::Error::source(&err).unwrap().to_string();
        assert!(source.contains("`http://`"), "{source}");
    }

    #[test]
    fn credentials_that_could_never_authenticate_are_refused_unshown() {
        let socks = "socks5h://proxy.example.com";
        let long = "x".repeat(256);

        for (url, user, pass, expected) in [
            (socks, Some("alice"), None, ProxyConfigError::Socks5Password),
            (
                socks,
                Some(""),
                Some("hunter2"),
                ProxyConfigError::Socks5Username,
            ),
            (
                socks,
                Some("alice"),
                Some(long.as_str()),
                ProxyConfigError::Socks5Password,
            ),
            (
                "http://proxy.example.com",
                Some("al:ice"),
                Some("hunter2"),
                ProxyConfigError::HttpUsername,
            ),
            (
                socks,
                None,
                Some("hunter2"),
                ProxyConfigError::PasswordWithoutUsername,
            ),
        ] {
            let err = project(url, user, pass).unwrap_err();
            let shown = format!("{err} {err:?}");

            assert_eq!(format!("{err:?}"), format!("{expected:?}"));
            assert!(
                !shown.contains("hunter2") && !shown.contains("al:ice"),
                "{shown}"
            );
        }
    }

    #[test]
    fn configured_credentials_replace_the_urls() {
        let proxy = project(
            "socks5h://bob:pw@proxy.example.com",
            Some("alice"),
            Some("s3"),
        );

        let Ok(NetProxy::Socks5(server)) = proxy else {
            panic!("a socks5h URL is a SOCKS5 proxy");
        };

        let credentials = server.credentials.unwrap();
        assert_eq!(credentials.user, "alice");
        assert_eq!(credentials.pass.expose_secret(), "s3");

        let http = project("http://proxy.example.com", Some("alice"), None).unwrap();
        let NetProxy::Http(server) = http else {
            panic!("an http URL is an HTTP proxy");
        };
        assert_eq!(server.port, 8080);
        assert_eq!(server.credentials.unwrap().pass.expose_secret(), "");
    }

    #[test]
    fn a_password_command_is_taken_from_the_resolver_only() {
        let command = CommandConfig::Shell(String::from("pass show proxy"));
        let config = ProxyConfig {
            url: String::from("socks5://proxy.example.com"),
            username: Some(String::from("alice")),
            password: Some(Secret::Command(command.clone())),
        };

        let mut secrets = SecretResolver::new();
        let err = config.to_net_proxy(&secrets).unwrap_err();
        assert!(
            matches!(err, ProxyConfigError::PasswordUnresolved),
            "{err:?}"
        );

        secrets.insert(command, SecretString::from(String::from("s3")));
        let NetProxy::Socks5(server) = config.to_net_proxy(&secrets).unwrap() else {
            panic!("a socks5 URL is a SOCKS5 proxy");
        };
        assert_eq!(server.credentials.unwrap().pass.expose_secret(), "s3");
    }

    #[test]
    fn an_inherited_table_projects_onto_its_profile() {
        let account: TlsConfig = toml::from_str(
            "provider = \"native-tls\"\ncert = \"/ca.pem\"\nclient = { cert = \"/me.pem\", key = \"/me.key\" }",
        )
        .unwrap();

        let mut imap: TlsConfig = toml::from_str("cert = \"/imap.pem\"").unwrap();
        imap.inherit(&account);

        let view = profile_view(&imap, None, &SecretResolver::new()).unwrap();
        assert!(matches!(view.proxy, NetProxy::System));
        assert!(matches!(view.tls.provider, Some(TlsProvider::NativeTls)));
        assert_eq!(view.tls.server.unwrap().cert, PathBuf::from("/imap.pem"));
        assert_eq!(view.tls.client.unwrap().key, PathBuf::from("/me.key"));
    }
}
