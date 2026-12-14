//! # Secret
//!
//! Secrets resolved by io-process-std on real programs of the system: the
//! line a command prints, the reason of its failure, and a resolver running
//! one command once.

use io_free::{app, io::Io};
use pimalaya_config::{
    command::CommandConfig,
    secret::{Secret, SecretResolver},
};

app! {
    process: io_process_std;
}

/// Resolution runs on `app_async!` catalogues too, whose coroutines are
/// `Send`.
#[test]
fn the_resolution_is_send() {
    fn send<T: Send>(_: &T) {}

    let secret = Secret::Command(CommandConfig::Shell(String::from("pass show mail")));
    let mut resolver = SecretResolver::new();

    send(&secret.resolve(Io::<AppVocab>::new()));
    send(&resolver.resolve(Io::<AppVocab>::new(), &secret));
}

#[cfg(unix)]
mod unix {
    use std::fs;

    use io_free::run::Run;
    use pimalaya_config::{
        command::CommandConfig,
        secret::{Secret, SecretError, SecretResolver},
    };
    use secrecy::ExposeSecret;
    use tempfile::tempdir;

    use crate::App;

    fn shell(line: &str) -> Secret {
        Secret::Command(CommandConfig::Shell(String::from(line)))
    }

    fn resolve(secret: &Secret) -> Result<String, SecretError> {
        let mut app = App::new(&());
        let value = app.run(|io| secret.resolve(io))?;
        Ok(String::from(value.expose_secret()))
    }

    fn reason(secret: &Secret) -> String {
        resolve(secret).unwrap_err().reason
    }

    #[test]
    fn a_command_gives_the_first_line_it_prints() {
        let secret = shell(r"printf 'FAKE4242\r\nsecond\r\n'");
        assert_eq!(resolve(&secret).unwrap(), "FAKE4242");
    }

    #[test]
    fn a_command_reads_no_input() {
        let secret = shell("cat; echo FAKE4242");
        assert_eq!(resolve(&secret).unwrap(), "FAKE4242");
    }

    #[test]
    fn a_failed_command_gives_its_error_never_its_output() {
        let secret = shell("printf 'SECRET_%s' MARKER; echo locked >&2; exit 7");

        let err = resolve(&secret).unwrap_err();

        assert_eq!(err.reason, "locked");
        assert!(!format!("{err} {err:?}").contains("SECRET_MARKER"));
    }

    #[test]
    fn a_silent_failure_gives_its_exit_status() {
        let secret = shell("exit 7");
        assert_eq!(reason(&secret), "/bin/sh failed with exit status: 7");
    }

    #[test]
    fn a_command_killed_by_a_signal_says_so() {
        let secret = shell("kill -9 $$");
        assert_eq!(reason(&secret), "/bin/sh ended by a signal");
    }

    #[test]
    fn a_program_that_cannot_start_says_why() {
        let secret = Secret::Command(CommandConfig::Argv {
            program: String::from("/nonexistent/secret-helper"),
            args: Vec::new(),
        });

        assert!(!reason(&secret).is_empty());
    }

    #[test]
    fn a_resolver_runs_each_command_once() {
        let dir = tempdir().unwrap();
        let runs = dir.path().join("runs");
        let line = format!("printf run >> '{0}'; cat '{0}'", runs.display());
        let secret = shell(&line);

        let mut app = App::new(&());
        let mut resolver = SecretResolver::new();

        for _ in 0..2 {
            let value = app.run(|io| resolver.resolve(io, &secret)).unwrap();
            assert_eq!(value.expose_secret(), "run");
        }

        assert_eq!(fs::read_to_string(&runs).unwrap(), "run");
    }
}
