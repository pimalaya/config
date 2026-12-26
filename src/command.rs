//! A command as a configuration writes it.
//!
//! [`CommandConfig`] is the configured shape, kept as written: comparable,
//! ordered, hashable and cheap to clone. [`CommandConfig::argv`] is what
//! runs it, through io-process's `ProcessExec` or a process the caller
//! builds.
//!
//! Two TOML shapes are accepted:
//!
//! - **String**: `command = "pass show foo"`. The whole string is
//!   handed to the platform shell: `/bin/sh -c "<string>"` on Unix,
//!   `cmd /C "<string>"` on Windows. Use this when you want pipes,
//!   glob expansion, env substitution, etc.
//! - **Sequence of strings**: `command = ["pass", "show", "foo"]`.
//!   First element is the program, the rest are its arguments. No
//!   shell is involved, so quoting/whitespace rules are the kernel
//!   exec rules.
//!
//! The key holding a command is `command`, and `cmd` is its alias: a
//! field of this crate reading one accepts both, and so should a
//! consumer's, through `#[serde(alias = "cmd")]`.
//!
//! Empty inputs (empty string, blank string, empty array) are
//! deserialization errors. A command is written back in the shape it was
//! read as.
//!
//! A hook command may run under a [`Timeout`], a key of its own read
//! beside `command`, which the caller enforces.

use core::{fmt, iter, time::Duration};

use alloc::{borrow::ToOwned, string::String, vec, vec::Vec};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{Error, SeqAccess, Visitor},
    ser::SerializeSeq,
};

use crate::duration;

/// A command as a configuration writes it: a shell line, or a program
/// and its arguments.
///
/// A field holding one is keyed `command`, `cmd` its alias.
///
/// The two are distinct values, and comparing them never crosses the
/// variants: a `Shell` line and the `Argv` spelling that runs it through
/// the platform shell do the same thing and are still not equal here.
/// Treating one as the other means guessing what a configuration meant,
/// and a caller keyed on this, resolving a credential by command, is the
/// last place to guess.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CommandConfig {
    /// A shell command line, run through the platform shell.
    Shell(String),
    /// A program and its arguments, run with no shell in between.
    Argv {
        /// The program to execute.
        program: String,
        /// Its arguments, empty for a program taking none. The program
        /// is a field of its own so an argv cannot be empty, which the
        /// shape a sequence deserializes from would otherwise allow.
        args: Vec<String>,
    },
}

impl CommandConfig {
    /// The program then its arguments, the platform shell and its flag
    /// first for a [`Shell`](Self::Shell) line: `/bin/sh -c <line>` on
    /// Unix, `cmd /C <line>` on Windows.
    pub fn argv(&self) -> Vec<String> {
        match self {
            Self::Shell(line) => {
                let (program, flag) = shell_program();
                vec![program.to_owned(), flag.to_owned(), line.clone()]
            }
            Self::Argv { program, args } => iter::once(program).chain(args).cloned().collect(),
        }
    }
}

impl<'de> Deserialize<'de> for CommandConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(CommandVisitor)
    }
}

impl Serialize for CommandConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Shell(line) => serializer.serialize_str(line),
            Self::Argv { program, args } => {
                let mut seq = serializer.serialize_seq(Some(args.len() + 1))?;
                seq.serialize_element(program)?;

                for arg in args {
                    seq.serialize_element(arg)?;
                }

                seq.end()
            }
        }
    }
}

/// Writes the command as a user would type it: a shell line as written,
/// a program and its arguments joined by spaces, each quoted for a POSIX
/// shell when it needs to be.
impl fmt::Display for CommandConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (program, args) = match self {
            Self::Shell(line) => return f.write_str(line),
            Self::Argv { program, args } => (program, args),
        };

        for (i, word) in iter::once(program).chain(args).enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }

            let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);

            if !word.is_empty() && word.chars().all(plain) {
                f.write_str(word)?;
            } else {
                write!(f, "'{}'", word.replace('\'', r"'\''"))?;
            }
        }

        Ok(())
    }
}

/// How long a hook command may run, read under `timeout` beside its
/// `command` as [`crate::duration`] reads a duration (`"90s"`, `"5m"`, `90`).
///
/// No key means no timeout. When it passes, the caller sends the command
/// `SIGTERM`, then kills it once [`Timeout::GRACE`] has passed too.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Timeout(pub Duration);

impl Timeout {
    /// How long a command has to end after `SIGTERM` before it is killed.
    pub const GRACE: Duration = Duration::from_secs(5);
}

impl<'de> Deserialize<'de> for Timeout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let duration = duration::deserialize(deserializer)?;

        if duration.is_zero() {
            return Err(D::Error::custom(
                "Invalid timeout of zero, omit `timeout` for a command running until it ends",
            ));
        }

        Ok(Self(duration))
    }
}

impl Serialize for Timeout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        duration::serialize(&self.0, serializer)
    }
}

/// The platform shell and the flag making it run a line: `/bin/sh -c`
/// on Unix, `cmd /C` on Windows.
fn shell_program() -> (&'static str, &'static str) {
    if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("/bin/sh", "-c")
    }
}

struct CommandVisitor;

impl<'de> Visitor<'de> for CommandVisitor {
    type Value = CommandConfig;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(
            "a shell command line (string, wrapped through the platform shell) \
             or a non-empty list of strings (program + args)",
        )
    }

    fn visit_str<E: Error>(self, v: &str) -> Result<Self::Value, E> {
        let line = v.trim();

        if line.is_empty() {
            return Err(E::custom("command cannot be empty"));
        }

        Ok(CommandConfig::Shell(line.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let Some(program) = seq.next_element::<String>()? else {
            return Err(<A::Error as Error>::custom("command cannot be empty"));
        };

        let mut args = Vec::new();

        while let Some(arg) = seq.next_element::<String>()? {
            args.push(arg);
        }

        Ok(CommandConfig::Argv { program, args })
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use alloc::{format, string::String, vec, vec::Vec};

    use serde::{Deserialize, Serialize};

    use crate::command::{CommandConfig, Timeout};

    #[derive(Debug, Deserialize, Serialize)]
    struct Wrap {
        cmd: CommandConfig,
    }

    #[test]
    fn a_configured_command_round_trips_as_the_shape_it_was_written_in() {
        for written in [
            r#"cmd = "pass show foo""#,
            r#"cmd = ["pass", "show", "foo"]"#,
        ] {
            let parsed: Wrap = toml::from_str(written).unwrap();
            assert_eq!(toml::to_string(&parsed).unwrap().trim(), written);
        }
    }

    #[test]
    fn an_empty_command_is_refused() {
        for written in [r#"cmd = """#, "cmd = \"  \\t \"", "cmd = []"] {
            let err = toml::from_str::<Wrap>(written).unwrap_err();
            assert_eq!(err.message(), "command cannot be empty", "{written}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_line_and_its_argv_spelling_are_two_values() {
        let shell = CommandConfig::Shell(String::from("pass show foo"));
        let argv = CommandConfig::Argv {
            program: String::from("/bin/sh"),
            args: vec![String::from("-c"), String::from("pass show foo")],
        };

        assert_ne!(shell, argv);
        assert_eq!(shell.argv(), argv.argv());
    }

    #[cfg(unix)]
    #[test]
    fn argv_is_the_program_then_its_arguments() {
        let shell = CommandConfig::Shell(String::from("pass show 'work mail' | head -1"));
        let expected = ["/bin/sh", "-c", "pass show 'work mail' | head -1"];
        assert_eq!(shell.argv(), expected.map(String::from).to_vec());

        let argv = CommandConfig::Argv {
            program: String::from("pass"),
            args: vec![String::from("show"), String::from("work mail")],
        };
        let expected: Vec<String> = ["pass", "show", "work mail"].map(String::from).to_vec();
        assert_eq!(argv.argv(), expected);
    }

    #[derive(Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Hook {
        command: Option<CommandConfig>,
        timeout: Option<Timeout>,
    }

    #[test]
    fn a_timeout_reads_as_a_duration_and_is_optional() {
        for (written, secs) in [("90", 90), ("\"90s\"", 90), ("\"5m\"", 300)] {
            let hook: Hook = toml::from_str(&format!("timeout = {written}")).unwrap();
            assert_eq!(hook.timeout, Some(Timeout(Duration::from_secs(secs))));
        }

        let hook: Hook = toml::from_str("command = \"true\"").unwrap();
        assert_eq!(hook.timeout, None);

        let hook: Hook = toml::from_str("timeout = 300").unwrap();
        assert_eq!(toml::to_string(&hook).unwrap().trim(), "timeout = \"5m\"");
    }

    #[test]
    fn a_timeout_of_zero_or_no_duration_is_refused() {
        for written in ["0", "\"0\"", "\"0s\""] {
            let err = toml::from_str::<Hook>(&format!("timeout = {written}")).unwrap_err();
            assert_eq!(
                err.message(),
                "Invalid timeout of zero, omit `timeout` for a command running \
                 until it ends",
                "{written}"
            );
        }

        let err = toml::from_str::<Hook>("timeout = \"6mo\"").unwrap_err();
        assert!(
            err.message().starts_with("Invalid duration \"6mo\""),
            "{err}"
        );
    }

    #[test]
    fn a_command_is_shown_as_a_user_would_type_it() {
        let argv = CommandConfig::Argv {
            program: String::from("sh"),
            args: vec![
                String::from("-c"),
                String::from("echo \"it's locked\" >&2; exit 1"),
            ],
        };

        assert_eq!(
            format!("{argv}"),
            "sh -c 'echo \"it'\\''s locked\" >&2; exit 1'"
        );
    }
}
