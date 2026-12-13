//! # Secret
//!
//! Secret resolution on a catalogue whose process module is scripted: it
//! answers each program from its view and records each run.

use std::{collections::BTreeMap, sync::Arc, thread};

use io_free::run::Run;
use io_process::ProcessOutput;
use pimalaya_config::{
    command::CommandConfig,
    secret::{Secret, SecretError, SecretResolver},
};
use secrecy::{ExposeSecret, SecretString};

/// The process module: answers each argv from its view, records each run.
mod process {
    use std::collections::BTreeMap;

    use io_free::{
        app::{self, Serve},
        buffer::HostBuffers,
        pump::Answer,
        vocab::Yields,
    };
    use io_process::{ProcessCommand, ProcessExec, ProcessOutput, ProcessSlot};

    /// The output of each program, by argv; any other is not found.
    pub struct Script(pub BTreeMap<Vec<String>, ProcessOutput>);

    impl AsRef<Script> for Script {
        fn as_ref(&self) -> &Script {
            self
        }
    }

    /// Answers from [`Script`], recording each command run.
    pub struct ProcessScripted<'a> {
        script: &'a Script,
        pub runs: Vec<ProcessCommand>,
    }

    impl<'a> app::Module<'a> for ProcessScripted<'a> {
        type Vocab = ProcessExec;
        type View = &'a Script;

        fn new(script: &'a Script) -> Self {
            let runs = Vec::new();
            Self { script, runs }
        }
    }

    impl<V: Yields<ProcessExec>> Serve<ProcessExec, V> for ProcessScripted<'_> {
        fn serve<B: HostBuffers>(&mut self, command: ProcessCommand, answer: Answer<'_, V, B>) {
            let output = match self.script.0.get(&command.argv) {
                Some(output) => output.clone(),
                None => ProcessOutput {
                    status: None,
                    stdout: Vec::new(),
                    stderr: b"No such file or directory".to_vec(),
                },
            };

            self.runs.push(command);
            answer.reply(V::reply(output));
        }
    }

    pub type Module<'a> = ProcessScripted<'a>;
    pub type Slot = ProcessSlot;
}

io_free::app! {
    process: process;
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

fn script(outputs: impl IntoIterator<Item = (CommandConfig, ProcessOutput)>) -> process::Script {
    let outputs = outputs.into_iter().map(|(cmd, out)| (cmd.argv(), out));
    process::Script(BTreeMap::from_iter(outputs))
}

#[test]
fn a_failed_helper_never_exposes_its_stdout() {
    let locked = shell("pass show mail; printf locked >&2; exit 7");
    let silent = shell("pass show mail; exit 7");
    let killed = shell("pass show mail; kill $$");

    let script = script([
        (
            locked.clone(),
            output(Some(7), "SECRET_MARKER\n", "locked\n"),
        ),
        (silent.clone(), output(Some(7), "SECRET_MARKER\n", "")),
        (killed.clone(), output(None, "SECRET_MARKER\n", "")),
    ]);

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
        let mut app = App::new(&script);
        let secret = Secret::Command(command.clone());
        let err = app.run(|io| secret.resolve(io)).unwrap_err();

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

    let script = script([]);
    let mut app = App::new(&script);
    let secret = Secret::Command(missing.clone());
    let err = app.run(|io| secret.resolve(io)).unwrap_err();

    assert_eq!(
        err,
        SecretError {
            command: missing,
            reason: String::from("No such file or directory"),
        }
    );
}

#[test]
fn a_successful_helper_returns_its_first_line_and_reads_no_input() {
    let command = shell("pass show mail");
    let script = script([(command.clone(), output(Some(0), "FAKE4242\r\nsecond\n", ""))]);

    let mut app = App::new(&script);
    let secret = Secret::Command(command.clone());
    let value = app.run(|io| secret.resolve(io)).unwrap();

    assert_eq!(value.expose_secret(), "FAKE4242");

    let runs = &app.modules.process.runs;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].argv, command.argv());
    assert!(runs[0].stdin.is_empty());
}

#[test]
fn a_literal_runs_nothing() {
    let script = script([]);
    let mut app = App::new(&script);
    let secret = Secret::Raw(SecretString::from(String::from("FAKE4242")));
    let value = app.run(|io| secret.resolve(io)).unwrap();

    assert_eq!(value.expose_secret(), "FAKE4242");
    assert!(app.modules.process.runs.is_empty());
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

    let script = script([
        (first.clone(), output(Some(0), "one", "")),
        (second.clone(), output(Some(0), "two", "")),
    ]);

    let mut app = App::new(&script);
    let mut resolver = SecretResolver::new();

    for (command, expected) in [
        (&first, "one"),
        (&second, "two"),
        (&first, "one"),
        (&argv, "one"),
        (&argv, "one"),
    ] {
        let secret = Secret::Command(command.clone());
        let value = app.run(|io| resolver.resolve(io, &secret)).unwrap();
        assert_eq!(value.expose_secret(), expected);
    }

    assert_eq!(app.modules.process.runs.len(), 3);
}

#[test]
fn a_failed_command_is_not_kept() {
    let command = shell("pass show mail");
    let script = script([(command.clone(), output(Some(1), "", "locked"))]);

    let mut app = App::new(&script);
    let mut resolver = SecretResolver::new();
    let secret = Secret::Command(command);

    assert!(app.run(|io| resolver.resolve(io, &secret)).is_err());
    assert!(app.run(|io| resolver.resolve(io, &secret)).is_err());
    assert!(resolver.get(&secret).is_none());
    assert_eq!(app.modules.process.runs.len(), 2);
}

/// Resolved once before any session, the resolver answers every worker
/// without running anything.
#[test]
fn a_filled_resolver_is_shared_by_every_worker() {
    let command = shell("pass show mail");
    let script = script([(command.clone(), output(Some(0), "FAKE4242", ""))]);

    let mut app = App::new(&script);
    let mut resolver = SecretResolver::new();
    let secret = Secret::Command(command.clone());
    let literal = Secret::Raw(SecretString::from(String::from("raw")));
    let unknown = Secret::Command(shell("pass show other"));

    app.run(|io| resolver.resolve(io, &secret)).unwrap();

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

    assert_eq!(app.modules.process.runs.len(), 1);
}

#[test]
fn a_value_handed_to_the_resolver_runs_nothing() {
    let command = shell("exit 1");
    let mut resolver = SecretResolver::new();
    let secret = Secret::Command(command.clone());
    assert!(resolver.get(&secret).is_none());

    resolver.insert(command, SecretString::from(String::from("FAKE4242")));

    let script = script([]);
    let mut app = App::new(&script);
    let value = app.run(|io| resolver.resolve(io, &secret)).unwrap();

    assert_eq!(value.expose_secret(), "FAKE4242");
    assert!(app.modules.process.runs.is_empty());
}

/// Resolution runs on `app_async!` catalogues too, whose coroutines are
/// `Send`.
#[test]
fn the_resolution_is_send() {
    fn send<T: Send>(_: &T) {}

    let secret = Secret::Command(shell("pass show mail"));
    let mut resolver = SecretResolver::new();

    send(&secret.resolve(io_free::io::Io::<AppVocab>::new()));
    send(&resolver.resolve(io_free::io::Io::<AppVocab>::new(), &secret));
}
