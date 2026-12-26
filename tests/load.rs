//! # Load
//!
//! `toml::load` on a catalogue of real hosts, io-fs-std over a temporary
//! directory and io-env-std, reading explicit paths: what the filesystem
//! answers, a path that is not UTF-8, layers that cannot merge, and a home
//! directory no variable names.

#![cfg(feature = "toml")]

#[cfg(unix)]
use std::{env, ffi::OsStr, os::unix::ffi::OsStrExt, process::Command};
use std::{fs, slice};

use io_free::{app, io::Io, run::Run};
use io_fs::{FsError, path::FsPath};
#[cfg(unix)]
use io_fs_std::fs_path_from_std;
use pimalaya_config::toml::{self, LoadError, TomlConfig};
use serde::Deserialize;
use tempfile::{TempDir, tempdir};

app! {
    fs: io_fs_std;
    env: io_env_std;
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    xs: Vec<i64>,
    #[serde(default, deserialize_with = "pimalaya_config::shell::expanded_opt")]
    dir: Option<String>,
}

impl TomlConfig for Config {
    type Account = ();

    fn project_name() -> &'static str {
        "test"
    }

    fn sample_url() -> &'static str {
        "https://example.org/config.sample.toml"
    }

    fn accounts(&self) -> impl Iterator<Item = (&str, bool)> {
        [].into_iter()
    }

    fn take_named_account(&mut self, _: &str) -> Option<(String, ())> {
        None
    }
}

/// A temporary directory holding the layers.
struct Dir {
    dir: TempDir,
}

impl Dir {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        Self { dir }
    }

    fn path(&self, rel: &str) -> String {
        self.dir.path().join(rel).to_string_lossy().into_owned()
    }

    fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) -> String {
        let path = self.path(rel);
        fs::write(&path, bytes).unwrap();
        path
    }
}

/// Loads `paths`.
fn load(paths: &[String]) -> Result<Config, LoadError> {
    let paths: Vec<FsPath> = paths.iter().map(FsPath::from).collect();
    load_exact(&paths)
}

/// Loads `paths`, spelled exactly.
fn load_exact(paths: &[FsPath]) -> Result<Config, LoadError> {
    let mut app = App::new(&());
    app.run(|io| toml::load::<Config, _>(io, paths))
}

#[test]
fn a_first_layer_that_cannot_be_read_fails_naming_it() {
    let dir = Dir::new();
    let folder = dir.dir.path().to_string_lossy().into_owned();

    let config = load(slice::from_ref(&folder));
    let Err(LoadError::Read { path, source }) = config else {
        panic!("{config:?}");
    };
    assert_eq!(path, folder);
    assert!(!matches!(source, FsError::NotFound));

    let binary = dir.write("binary.toml", [0xff, 0xfe]);
    let config = load(slice::from_ref(&binary));
    assert_eq!(
        config.unwrap_err().to_string(),
        format!("Read TOML config file `{binary}` error: not UTF-8")
    );
}

#[test]
fn layers_of_different_types_at_one_key_are_refused() {
    let dir = Dir::new();
    let base = dir.write("base.toml", "xs = [1]\n");
    let over = dir.write("over.toml", "xs = 2\n");

    let config = load(&[base, over]);
    assert_eq!(
        config.unwrap_err().to_string(),
        "Merge TOML subconfigs error: incompatible types at `$.xs`, base is array, override \
         is integer"
    );
}

/// The loader runs on `app_async!` catalogues too, whose coroutines are
/// `Send`.
#[test]
fn the_loader_is_send() {
    fn send<T: Send>(_: &T) {}

    let paths = Vec::new();
    send(&toml::load::<Config, AppVocab>(Io::new(), &paths));
}

/// A leading `~` is the user's home directory without `HOME` too, as in a
/// system service, never a directory of that name. The test runs again in a
/// child process holding no such variable.
#[cfg(unix)]
#[test]
fn a_tilde_expands_without_home() {
    const TEST: &str = "a_tilde_expands_without_home";

    if env::var_os("HOME").is_some() {
        let mut child = Command::new(env::current_exe().unwrap());
        let output = child.args([TEST, "--exact"]).env_remove("HOME").output();
        let output = output.unwrap();
        let shown = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{shown}");
        return;
    }

    let dir = Dir::new();
    let path = dir.write("config.toml", "dir = \"~/mail\"\n");
    let mail = load(&[path]).unwrap().dir.unwrap();

    assert!(mail.starts_with('/') && mail.ends_with("/mail"), "{mail}");
}

/// A `-c` path that is not UTF-8 is read at its exact path, never at its
/// lossy text, and a missing one shows lossily.
#[cfg(unix)]
#[test]
fn an_explicit_path_not_utf8_is_read_exactly() {
    let dir = Dir::new();
    let path = dir.dir.path().join(OsStr::from_bytes(b"conf\xffig.toml"));
    fs::write(&path, "xs = [7]\n").unwrap();

    let exact = fs_path_from_std(&path);
    let config = load_exact(slice::from_ref(&exact));
    assert_eq!(config.unwrap().xs, [7]);

    let lossy = path.to_string_lossy().into_owned();
    let config = load(slice::from_ref(&lossy));
    assert!(matches!(config, Err(LoadError::Missing(_))), "{config:?}");

    let missing = dir.dir.path().join(OsStr::from_bytes(b"ty\xffpo.toml"));
    let missing = fs_path_from_std(&missing);
    let config = load_exact(slice::from_ref(&missing));
    let Err(LoadError::Missing(err)) = config else {
        panic!("{config:?}");
    };
    assert_eq!(err.path, dir.path("ty\u{FFFD}po.toml"));
}
