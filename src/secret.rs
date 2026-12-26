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

    /// Drops the value of `secret`, a server having refused it, so that
    /// the next resolution runs its command again; a literal keeps its
    /// value.
    pub fn forget(&mut self, secret: &Secret) {
        if let Secret::Command(command) = secret {
            self.resolved.remove(command);
        }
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
    extern crate std;

    use core::{future::Future, pin::pin};
    use std::thread;

    use alloc::{
        borrow::ToOwned,
        format,
        string::{String, ToString},
        sync::Arc,
        vec,
        vec::Vec,
    };

    use io_free::{
        buffer::ReadBuffer,
        io::Io,
        pump::{Pump, PumpState},
        vocab,
    };
    use io_process::{ProcessCommand, ProcessExec, ProcessOutput};
    use secrecy::{ExposeSecret, SecretString};
    use serde::{Deserialize, Serialize};

    use crate::{
        command::CommandConfig,
        secret::{Secret, SecretError, SecretResolver},
    };

    vocab! {
        Test, TestYield, TestOutput {
            Exec(ProcessExec),
        }
    }

    /// Runs `coroutine`, answering each program run with `exec`, and
    /// returns its output with the commands it ran.
    fn run<F: Future>(
        coroutine: F,
        mut exec: impl FnMut(&ProcessCommand) -> ProcessOutput,
    ) -> (F::Output, Vec<ProcessCommand>) {
        let coroutine = pin!(coroutine);
        let mut pump = Pump::<Test, _, _>::new(coroutine, ReadBuffer::new(1, 1));
        let mut runs = Vec::new();

        let output = loop {
            match pump.resume() {
                PumpState::Yielded {
                    request: TestYield::Exec(command),
                    answer,
                } => {
                    answer.reply(TestOutput::Exec(exec(&command)));
                    runs.push(command);
                }
                PumpState::Complete(output) => break output,
            }
        };

        (output, runs)
    }

    fn io() -> Io<Test> {
        Io::new()
    }

    fn shell(line: &str) -> CommandConfig {
        CommandConfig::Shell(line.to_owned())
    }

    fn output(status: Option<i32>, stdout: &str, stderr: &str) -> ProcessOutput {
        ProcessOutput {
            status,
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    /// Answers each command from `outputs`, by its argv.
    fn answers(
        outputs: &[(CommandConfig, ProcessOutput)],
    ) -> impl FnMut(&ProcessCommand) -> ProcessOutput {
        move |command| {
            let found = outputs.iter().find(|(cmd, _)| cmd.argv() == command.argv);
            found.expect("a command of the test").1.clone()
        }
    }

    fn no_program(_: &ProcessCommand) -> ProcessOutput {
        unreachable!("no program to run")
    }

    #[test]
    fn a_failed_helper_never_exposes_its_stdout() {
        let locked = shell("pass show mail; printf locked >&2; exit 7");
        let silent = shell("pass show mail; exit 7");
        let killed = shell("pass show mail; kill $$");

        let outputs = [
            (
                locked.clone(),
                output(Some(7), "SECRET_MARKER\n", "locked\n"),
            ),
            (silent.clone(), output(Some(7), "SECRET_MARKER\n", "")),
            (killed.clone(), output(None, "SECRET_MARKER\n", "")),
        ];

        let program = locked.argv()[0].clone();

        for (command, expected) in [
            (
                locked,
                "Secret command error: locked, run `pass show mail; printf locked >&2; exit 7` \
                 yourself to see why"
                    .to_owned(),
            ),
            (
                silent,
                format!(
                    "Secret command error: {program} failed with exit status: 7, run `pass show \
                     mail; exit 7` yourself to see why"
                ),
            ),
            (
                killed,
                format!(
                    "Secret command error: {program} ended by a signal, run `pass show mail; kill \
                     $$` yourself to see why"
                ),
            ),
        ] {
            let secret = Secret::Command(command.clone());
            let (value, _) = run(secret.resolve(io()), answers(&outputs));
            let err = value.unwrap_err();

            assert_eq!(err.to_string(), expected);
            assert_eq!(err.command, command);
            assert!(!format!("{err:?}").contains("SECRET_MARKER"));
        }
    }

    #[test]
    fn a_command_that_cannot_start_reports_why() {
        let missing = CommandConfig::Argv {
            program: String::from("pass-missing"),
            args: Vec::new(),
        };

        let secret = Secret::Command(missing.clone());
        let (value, _) = run(secret.resolve(io()), |_| {
            output(None, "", "No such file or directory")
        });

        assert_eq!(
            value.unwrap_err(),
            SecretError {
                command: missing,
                reason: String::from("No such file or directory"),
            }
        );
    }

    #[test]
    fn a_successful_helper_returns_its_first_line_and_reads_no_input() {
        let command = shell("pass show mail");
        let secret = Secret::Command(command.clone());

        let (value, runs) = run(secret.resolve(io()), |_| {
            output(Some(0), "FAKE4242\r\nsecond\n", "")
        });

        assert_eq!(value.unwrap().expose_secret(), "FAKE4242");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].argv, command.argv());
        assert!(runs[0].stdin.is_empty());
    }

    #[test]
    fn a_literal_runs_nothing() {
        let secret = Secret::Raw(SecretString::from(String::from("FAKE4242")));
        let (value, runs) = run(secret.resolve(io()), no_program);

        assert_eq!(value.unwrap().expose_secret(), "FAKE4242");
        assert!(runs.is_empty());
    }

    /// The two shapes are two commands, whatever they run: the memo compares
    /// what the configuration wrote.
    #[cfg(unix)]
    #[test]
    fn a_resolver_runs_each_command_once() {
        let first = shell("pass show first");
        let second = shell("pass show second");
        let argv = CommandConfig::Argv {
            program: String::from("/bin/sh"),
            args: vec![String::from("-c"), String::from("pass show first")],
        };

        let outputs = [
            (first.clone(), output(Some(0), "one", "")),
            (second.clone(), output(Some(0), "two", "")),
        ];

        let mut resolver = SecretResolver::new();
        let mut runs = 0;

        for (command, expected) in [
            (&first, "one"),
            (&second, "two"),
            (&first, "one"),
            (&argv, "one"),
            (&argv, "one"),
        ] {
            let secret = Secret::Command(command.clone());
            let (value, ran) = run(resolver.resolve(io(), &secret), answers(&outputs));
            assert_eq!(value.unwrap().expose_secret(), expected);
            runs += ran.len();
        }

        assert_eq!(runs, 3);
    }

    #[test]
    fn a_failed_command_is_not_kept() {
        let secret = Secret::Command(shell("pass show mail"));
        let mut resolver = SecretResolver::new();

        for _ in 0..2 {
            let (value, runs) = run(resolver.resolve(io(), &secret), |_| {
                output(Some(1), "", "locked")
            });
            assert!(value.is_err());
            assert_eq!(runs.len(), 1);
        }

        assert!(resolver.get(&secret).is_none());
    }

    /// Filled before any session, the resolver answers every worker without
    /// running anything.
    #[test]
    fn a_filled_resolver_is_shared_by_every_worker() {
        let command = shell("pass show mail");
        let secret = Secret::Command(command.clone());
        let literal = Secret::Raw(SecretString::from(String::from("raw")));
        let unknown = Secret::Command(shell("pass show other"));

        let mut resolver = SecretResolver::new();
        resolver.insert(command, SecretString::from(String::from("FAKE4242")));

        let resolver = Arc::new(resolver);
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let resolver = Arc::clone(&resolver);
                let (secret, literal, unknown) = (secret.clone(), literal.clone(), unknown.clone());

                thread::spawn(move || {
                    let value = resolver.get(&secret).unwrap();
                    assert_eq!(value.expose_secret(), "FAKE4242");
                    assert_eq!(resolver.get(&literal).unwrap().expose_secret(), "raw");
                    assert!(resolver.get(&unknown).is_none());
                })
            })
            .collect();

        for worker in workers {
            worker.join().unwrap();
        }
    }

    #[test]
    fn a_value_handed_to_the_resolver_runs_nothing() {
        let command = shell("exit 1");
        let mut resolver = SecretResolver::new();
        let secret = Secret::Command(command.clone());
        assert!(resolver.get(&secret).is_none());

        resolver.insert(command, SecretString::from(String::from("FAKE4242")));

        let (value, runs) = run(resolver.resolve(io(), &secret), no_program);
        assert_eq!(value.unwrap().expose_secret(), "FAKE4242");
        assert!(runs.is_empty());
    }

    /// A forgotten command runs again on its next resolution, a literal
    /// answering itself still.
    #[test]
    fn a_forgotten_command_runs_again() {
        let secret = Secret::Command(shell("pass show mail"));
        let literal = Secret::Raw(SecretString::from(String::from("raw")));
        let mut resolver = SecretResolver::new();
        let mut runs = 0;

        for forget in [false, true, false] {
            if forget {
                resolver.forget(&secret);
                resolver.forget(&literal);
                assert!(resolver.get(&secret).is_none());
            }
            let (value, ran) = run(resolver.resolve(io(), &secret), |_| {
                output(Some(0), "FAKE4242", "")
            });
            assert_eq!(value.unwrap().expose_secret(), "FAKE4242");
            runs += ran.len();
        }

        assert_eq!(runs, 2);
        assert_eq!(resolver.get(&literal).unwrap().expose_secret(), "raw");
    }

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
