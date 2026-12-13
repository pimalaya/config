//! Secrets a configuration holds: a literal, or a command printing it.
//!
//! [`Secret::resolve`] is a coroutine running the command through
//! io-process's `ProcessExec`. [`SecretResolver`] memoizes those runs, so a
//! command named by several fields runs once; filled before any session, it
//! answers every worker through [`SecretResolver::get`], without I/O, shared
//! read-only (`Arc<SecretResolver>`).

use core::{error::Error, fmt};

use alloc::{
    borrow::ToOwned,
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};

use io_free::{io::Io, vocab::Yields};
use io_process::{ProcessAsk, ProcessCommand, ProcessExec};
use log::{debug, trace};
use secrecy::{ExposeSecret, SecretString};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, Error as _, MapAccess, Visitor},
};

use crate::command::CommandConfig;

/// The refusal of a secret written as a bare value.
const BARE: &str =
    "a secret is a table: `raw` for a literal value, `command` for a command printing it";

/// The refusal of a `raw` secret holding no string.
const RAW_NOT_STRING: &str = "a secret's `raw` is a string";

/// The keys a secret table reads, as an unknown one is told.
const KEYS: &[&str] = &["raw", "command"];

/// A secret command that failed.
///
/// It names the command as configured, for the user to run, and why it
/// failed, never what it printed on its standard output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SecretError {
    /// The command as configured.
    pub command: CommandConfig,
    /// Its trimmed standard error, or its program and how it ended when it
    /// wrote none.
    pub reason: String,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { command, reason } = self;
        write!(
            f,
            "Secret command error: {reason}, run `{command}` yourself to see why"
        )
    }
}

impl Error for SecretError {}

/// A secret value: a literal of the configuration, or a command whose
/// standard output holds it.
///
/// It reads from a table holding `raw` or `command`, `cmd` its alias. See
/// [`crate::command`] for the shapes a command takes.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Secret {
    /// A literal secret value read straight from the config.
    Raw(#[serde(serialize_with = "expose")] SecretString),
    /// A command whose standard output is the secret value.
    Command(CommandConfig),
}

impl Secret {
    /// Resolves the secret, running the command through `ProcessExec` and
    /// taking the first line of its output for
    /// [`Command`](Self::Command).
    ///
    /// The host decides the command's input: the family's hosts lend it the
    /// terminal when there is one, so that it can prompt. A failure names
    /// the command as configured and never holds its standard output; the
    /// value is never logged, and neither are the arguments.
    pub async fn resolve<V>(&self, io: Io<V>) -> Result<SecretString, SecretError>
    where
        V: Yields<ProcessExec>,
    {
        let command = match self {
            Self::Raw(secret) => return Ok(secret.clone()),
            Self::Command(command) => command,
        };

        let argv = command.argv();
        let program = argv.first().cloned().unwrap_or_default();

        debug!("resolve secret command");
        trace!("program: {program}");

        let stdin = Vec::new();
        let output = io.exec(ProcessCommand { argv, stdin }).await;

        if output.status != Some(0) {
            let stderr = String::from_utf8_lossy(&output.stderr);

            let reason = match (stderr.trim(), output.status) {
                ("", Some(code)) => format!("{program} failed with exit status: {code}"),
                ("", None) => format!("{program} ended by a signal"),
                (stderr, _) => stderr.to_owned(),
            };

            let command = command.clone();
            return Err(SecretError { command, reason });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let secret = stdout.lines().next().unwrap_or_default();
        let secret = secret.trim_matches(['\r', '\n']);

        debug!("secret command resolved");

        Ok(SecretString::from(secret.to_string()))
    }
}

/// Reads a table holding `raw` or `command`, `cmd` its alias.
///
/// A refusal never echoes the value: a bare string, the natural mistake
/// for a literal, would be the secret itself.
impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(SecretVisitor)
    }
}

/// Resolves secrets once each, then answers them without I/O.
///
/// A configuration usually points several fields at one credential: an
/// account's IMAP and SMTP tables name the same password entry. A resolver
/// runs each distinct command once and hands its value to every field
/// naming it, distinct being [`CommandConfig`]'s own equality, which never
/// crosses the two shapes.
///
/// An application resolves every secret its accounts name before any
/// session, then shares the resolver read-only with its workers, which
/// call [`get`](Self::get). It holds the plaintext for as long as it lives.
#[derive(Debug, Default)]
pub struct SecretResolver {
    resolved: BTreeMap<CommandConfig, SecretString>,
}

impl SecretResolver {
    /// Builds a resolver with an empty memo.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolves `secret`, reusing the value of an identical command this
    /// resolver already ran or was handed.
    pub async fn resolve<V>(
        &mut self,
        io: Io<V>,
        secret: &Secret,
    ) -> Result<SecretString, SecretError>
    where
        V: Yields<ProcessExec>,
    {
        let Secret::Command(command) = secret else {
            return secret.resolve(io).await;
        };

        if let Some(resolved) = self.resolved.get(command) {
            debug!("reuse an already resolved secret command");
            return Ok(resolved.clone());
        }

        let resolved = secret.resolve(io).await?;
        self.resolved.insert(command.clone(), resolved.clone());

        Ok(resolved)
    }

    /// The value of `secret`: a literal as is, a command when this resolver
    /// already ran it or was handed its value, `None` otherwise.
    pub fn get(&self, secret: &Secret) -> Option<SecretString> {
        match secret {
            Secret::Raw(secret) => Some(secret.clone()),
            Secret::Command(command) => self.resolved.get(command).cloned(),
        }
    }

    /// Keeps `value` as the value of `command`, resolved elsewhere, so
    /// that no field naming it runs it.
    pub fn insert(&mut self, command: CommandConfig, value: SecretString) {
        self.resolved.insert(command, value);
    }
}

/// Visits a [`Secret`], refusing anything but a table with [`BARE`].
struct SecretVisitor;

impl<'de> Visitor<'de> for SecretVisitor {
    type Value = Secret;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a table holding `raw` or `command`")
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Secret, E> {
        Err(E::custom(BARE))
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Secret, E> {
        Err(E::custom(BARE))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Secret, E> {
        Err(E::custom(BARE))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Secret, E> {
        Err(E::custom(BARE))
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<Secret, E> {
        Err(E::custom(BARE))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Secret, A::Error> {
        let Some(key) = map.next_key::<String>()? else {
            return Err(A::Error::custom(BARE));
        };

        let secret = match key.as_str() {
            "raw" => Secret::Raw(map.next_value::<RawSecret>()?.0.into()),
            "command" | "cmd" => Secret::Command(map.next_value()?),
            key => return Err(A::Error::unknown_variant(key, KEYS)),
        };

        if map.next_key::<String>()?.is_some() {
            return Err(A::Error::custom(
                "a secret holds one of `raw` or `command`, not both",
            ));
        }

        Ok(secret)
    }
}

/// The value of a `raw` secret, refused with [`RAW_NOT_STRING`] when it
/// is no string.
struct RawSecret(String);

impl<'de> Deserialize<'de> for RawSecret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_string(RawSecretVisitor)
    }
}

/// Visits a [`RawSecret`].
struct RawSecretVisitor;

impl Visitor<'_> for RawSecretVisitor {
    type Value = RawSecret;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a string")
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<RawSecret, E> {
        Err(E::custom(RAW_NOT_STRING))
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<RawSecret, E> {
        Err(E::custom(RAW_NOT_STRING))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<RawSecret, E> {
        Err(E::custom(RAW_NOT_STRING))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<RawSecret, E> {
        Err(E::custom(RAW_NOT_STRING))
    }

    fn visit_str<E: de::Error>(self, raw: &str) -> Result<RawSecret, E> {
        Ok(RawSecret(raw.to_owned()))
    }

    fn visit_string<E: de::Error>(self, raw: String) -> Result<RawSecret, E> {
        Ok(RawSecret(raw))
    }
}

/// Serializes a [`SecretString`] by exposing its inner value, so that a
/// configuration round trips back to the literal it came from.
fn expose<S: Serializer>(secret: &SecretString, serializer: S) -> Result<S::Ok, S::Error> {
    secret.expose_secret().serialize(serializer)
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use secrecy::ExposeSecret;
    use serde::{Deserialize, Serialize};

    use crate::{command::CommandConfig, secret::Secret};

    #[derive(Debug, Deserialize, Serialize)]
    struct Account {
        password: Secret,
    }

    /// Either key reads the command, which is written back as `command`.
    #[test]
    fn cmd_is_the_alias_of_command() {
        for key in ["cmd", "command"] {
            let written = format!("password.{key} = \"pass show mail\"");
            let account: Account = toml::from_str(&written).unwrap();

            let Secret::Command(CommandConfig::Shell(line)) = &account.password else {
                panic!("`{key}` read no shell command");
            };
            assert_eq!(line, "pass show mail");

            let rewritten = toml::to_string(&account).unwrap();
            assert_eq!(rewritten.trim(), "[password]\ncommand = \"pass show mail\"");
        }
    }

    #[test]
    fn a_refused_secret_never_echoes_its_value() {
        let bare =
            "a secret is a table: `raw` for a literal value, `command` for a command printing it";

        for (written, expected) in [
            ("password = \"FAKE4242\"", bare),
            ("password = 4242", bare),
            ("password = true", bare),
            ("password = {}", bare),
            ("password.raw = 4242", "a secret's `raw` is a string"),
            (
                "password.lookup = \"FAKE4242\"",
                "unknown variant `lookup`, expected `raw` or `command`",
            ),
            (
                "password = { raw = \"FAKE4242\", command = \"x\" }",
                "a secret holds one of `raw` or `command`, not both",
            ),
        ] {
            let err = toml::from_str::<Account>(written).unwrap_err();
            assert_eq!(err.message(), expected, "{written}");
        }

        let account: Account = toml::from_str("password = { raw = \"FAKE4242\" }").unwrap();
        let Secret::Raw(raw) = &account.password else {
            panic!("no literal read");
        };
        assert_eq!(raw.expose_secret(), "FAKE4242");

        let rewritten = toml::to_string(&account).unwrap();
        assert_eq!(rewritten.trim(), "[password]\nraw = \"FAKE4242\"");
    }
}
