//! # Load
//!
//! `toml::load` on a catalogue: io-free-hosts' fs module over a temporary
//! directory, and a scripted env module recording each variable asked.

#![cfg(feature = "toml")]

use std::{collections::BTreeMap, fs, path::PathBuf};

use io_free::{
    fs::{FsError, path::FsPath},
    run::Run,
};
use pimalaya_config::{
    secret::Secret,
    toml::{self, ConfigMissingError, LoadError, ParseError, TomlConfig},
};
use secrecy::ExposeSecret;
use serde::Deserialize;
use tempfile::{TempDir, tempdir};

/// The env module: answers from its view, records each name asked.
mod env {
    use std::collections::BTreeMap;

    use io_free::{
        app::{self, Serve},
        buffer::HostBuffers,
        env::EnvGet,
        pump::Answer,
        slot,
        vocab::Yields,
    };

    /// The environment a test runs in.
    pub struct Vars(pub BTreeMap<String, String>);

    impl AsRef<Vars> for Vars {
        fn as_ref(&self) -> &Vars {
            self
        }
    }

    /// Answers from [`Vars`], recording each name asked.
    pub struct EnvScripted<'a> {
        vars: &'a Vars,
        pub asked: Vec<String>,
    }

    impl<'a> app::Module<'a> for EnvScripted<'a> {
        type Vocab = EnvGet;
        type View = &'a Vars;

        fn new(vars: &'a Vars) -> Self {
            let asked = Vec::new();
            Self { vars, asked }
        }
    }

    impl<V: Yields<EnvGet>> Serve<EnvGet, V> for EnvScripted<'_> {
        fn serve<B: HostBuffers>(&mut self, name: String, answer: Answer<'_, V, B>) {
            let value = self.vars.0.get(&name).cloned();
            self.asked.push(name);
            answer.reply(V::reply(Ok(value)));
        }
    }

    pub type Module<'a> = EnvScripted<'a>;
    pub type Slot = slot::Env;
}

io_free::app! {
    fs: io_free_hosts::fs::std;
    env: env;
}

const SAMPLE_URL: &str = "https://example.org/config.sample.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    xs: Vec<i64>,
    #[serde(default)]
    accounts: BTreeMap<String, Account>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    #[serde(default, deserialize_with = "pimalaya_config::shell::expanded_opt")]
    dir: Option<PathBuf>,
    #[serde(default)]
    dirs: Vec<Expanded>,
    store: Option<Store>,
    password: Option<Secret>,
    host: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Expanded(#[serde(deserialize_with = "pimalaya_config::shell::expanded")] String);

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Store {
    Maildir {
        #[serde(deserialize_with = "pimalaya_config::shell::expanded")]
        root: String,
    },
}

impl TomlConfig for Config {
    type Account = Account;

    fn project_name() -> &'static str {
        "test"
    }

    fn sample_url() -> &'static str {
        SAMPLE_URL
    }

    fn accounts(&self) -> impl Iterator<Item = (&str, bool)> {
        self.accounts.keys().map(|name| (name.as_str(), false))
    }

    fn take_named_account(&mut self, name: &str) -> Option<(String, Account)> {
        self.accounts.remove_entry(name)
    }
}

/// A temporary home: `home/` and `xdg/` under it.
struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("home/.config/test")).unwrap();
        fs::create_dir_all(dir.path().join("xdg/test")).unwrap();
        Self { dir }
    }

    fn path(&self, rel: &str) -> String {
        self.dir.path().join(rel).to_string_lossy().into_owned()
    }

    fn write(&self, rel: &str, text: &str) -> String {
        let path = self.path(rel);
        fs::write(&path, text).unwrap();
        path
    }

    /// `HOME` and `XDG_CONFIG_HOME` set to the temporary ones, and `vars`.
    fn vars(&self, vars: &[(&str, &str)]) -> env::Vars {
        let mut all = BTreeMap::from([
            (String::from("HOME"), self.path("home")),
            (String::from("XDG_CONFIG_HOME"), self.path("xdg")),
        ]);

        for (name, value) in vars {
            all.insert(name.to_string(), value.to_string());
        }

        env::Vars(all)
    }
}

/// Loads `paths` in `vars`, with the names the loader asked.
fn load(vars: &env::Vars, paths: &[String]) -> (Result<Config, LoadError>, Vec<String>) {
    let paths: Vec<FsPath> = paths.iter().map(FsPath::from).collect();
    load_exact(vars, &paths)
}

/// Loads `paths`, spelled exactly, in `vars`, with the names the loader
/// asked.
fn load_exact(vars: &env::Vars, paths: &[FsPath]) -> (Result<Config, LoadError>, Vec<String>) {
    let mut app = App::new(vars);
    let config = app.run(|io| toml::load::<Config, _>(io, paths));
    (config, app.modules.env.asked)
}

#[cfg(unix)]
#[test]
fn the_rc_file_layers_over_the_platform_one() {
    let home = Home::new();
    home.write(
        "xdg/test/config.toml",
        "xs = [1]\n[accounts.a]\nhost = \"x\"\n[accounts.b]\n",
    );
    home.write(
        "home/.testrc",
        "xs = [2]\n[accounts.a]\nhost = \"y\"\n[accounts.c]\n",
    );

    let (config, _) = load(&home.vars(&[]), &[]);
    let config = config.unwrap();

    assert_eq!(config.xs, [1, 2]);
    assert_eq!(config.accounts["a"].host.as_deref(), Some("y"));
    assert!(config.accounts.contains_key("b") && config.accounts.contains_key("c"));
}

/// `XDG_CONFIG_HOME` unset makes the platform path `~/.config`, the second
/// default path: one file, merged once.
#[cfg(unix)]
#[test]
fn a_file_named_twice_is_one_layer() {
    let home = Home::new();
    home.write("home/.config/test/config.toml", "xs = [1]\n");

    let mut vars = home.vars(&[]);
    vars.0.remove("XDG_CONFIG_HOME");

    let (config, _) = load(&vars, &[]);
    assert_eq!(config.unwrap().xs, [1]);

    std::os::unix::fs::symlink(
        home.path("home/.config/test/config.toml"),
        home.path("home/.testrc"),
    )
    .unwrap();

    let (config, _) = load(&vars, &[]);
    assert_eq!(config.unwrap().xs, [1]);
}

#[cfg(unix)]
#[test]
fn a_first_run_is_a_configuration_missing_at_the_platform_path() {
    let home = Home::new();
    let (config, asked) = load(&home.vars(&[]), &[]);

    let Err(LoadError::Missing(missing)) = config else {
        panic!("{config:?}");
    };

    assert_eq!(
        missing,
        ConfigMissingError {
            path: home.path("xdg/test/config.toml"),
            sample_url: SAMPLE_URL,
        }
    );
    assert_eq!(asked, ["HOME", "XDG_CONFIG_HOME"]);
}

#[test]
fn no_home_is_no_default_path() {
    let (config, _) = load(&env::Vars(BTreeMap::new()), &[]);
    assert!(
        matches!(config, Err(LoadError::NoDefaultPath)),
        "{config:?}"
    );
}

/// A mistyped `-c` path shows up as itself, not as a first run; a later
/// one is skipped.
#[test]
fn an_explicit_path_wins_over_both_defaults() {
    let home = Home::new();
    home.write("home/.testrc", "xs = [9]\n");
    let typo = home.path("typo.toml");

    let (config, asked) = load(&home.vars(&[]), std::slice::from_ref(&typo));
    let err = config.unwrap_err();

    assert_eq!(
        err.to_string(),
        format!("No configuration found at {typo}, start from the sample: {SAMPLE_URL}")
    );
    assert!(asked.is_empty(), "{asked:?}");

    let base = home.write("base.toml", "xs = [1]\n");
    let (config, _) = load(&home.vars(&[]), &[base, typo]);
    assert_eq!(config.unwrap().xs, [1]);
}

#[test]
fn a_first_layer_that_cannot_be_read_fails_naming_it() {
    let home = Home::new();
    let dir = home.path("home");

    let (config, _) = load(&home.vars(&[]), std::slice::from_ref(&dir));
    let Err(LoadError::Read { path, source }) = config else {
        panic!("{config:?}");
    };
    assert_eq!(path, dir);
    assert!(!matches!(source, FsError::NotFound));

    let binary = home.path("binary.toml");
    fs::write(&binary, [0xff, 0xfe]).unwrap();
    let (config, _) = load(&home.vars(&[]), std::slice::from_ref(&binary));
    assert_eq!(
        config.unwrap_err().to_string(),
        format!("Read TOML config file `{binary}` error: not UTF-8")
    );
}

/// The loader reads the variables the marked fields name, and only them: a
/// secret holding a `$` is never looked up.
#[cfg(unix)]
#[test]
fn a_marked_field_is_expanded_from_the_environment_read() {
    let home = Home::new();
    let path = home.write(
        "config.toml",
        r#"
[accounts.a]
dir = "~/mail"
dirs = ["$DIR/x", "${UNSET:-/tmp}/y", "$UNSET/z", "${EMPTY:-e}"]
store.maildir.root = "${DIR}/root"
password.raw = "pa$$word$SECRET"
"#,
    );

    let vars = home.vars(&[("DIR", "/srv"), ("EMPTY", "")]);
    let (config, asked) = load(&vars, &[path]);
    let mut config = config.unwrap();
    let (_, account) = config.take_account(Some("a")).unwrap();

    assert_eq!(account.dir, Some(PathBuf::from(home.path("home/mail"))));
    assert_eq!(
        account.dirs,
        ["/srv/x", "/tmp/y", "$UNSET/z", ""].map(|dir| Expanded(dir.into()))
    );
    assert_eq!(
        account.store,
        Some(Store::Maildir {
            root: String::from("/srv/root")
        })
    );

    let Some(Secret::Raw(password)) = account.password else {
        panic!("no literal read");
    };
    assert_eq!(password.expose_secret(), "pa$$word$SECRET");

    let mut asked = asked;
    asked.sort();
    assert_eq!(asked, ["DIR", "EMPTY", "HOME", "UNSET"]);
}

#[cfg(unix)]
#[test]
fn merged_layers_are_expanded_too() {
    let home = Home::new();
    let base = home.write("base.toml", "[accounts.a]\ndir = \"$DIR/a\"\n");
    let over = home.write("over.toml", "[accounts.a]\ndirs = [\"~\"]\n");

    let (config, _) = load(&home.vars(&[("DIR", "/srv")]), &[base, over]);
    let account = &config.unwrap().accounts["a"];

    assert_eq!(account.dir, Some(PathBuf::from("/srv/a")));
    assert_eq!(account.dirs, [Expanded(home.path("home"))]);
}

#[test]
fn a_parse_error_shows_its_position_never_its_line() {
    let home = Home::new();

    for (name, text, at) in [
        (
            "open.toml",
            "xs = []\n[accounts.a]\npassword.raw = \"FAKE-hunter2\n",
            3,
        ),
        ("unknown.toml", "[accounts.a]\nport = \"FAKE-hunter2\"\n", 2),
        (
            "bare.toml",
            "[accounts.a]\npassword = \"FAKE-hunter2\"\n",
            2,
        ),
    ] {
        let path = home.write(name, text);
        let (config, _) = load(&home.vars(&[]), std::slice::from_ref(&path));

        let Err(LoadError::Parse {
            path: Some(failed),
            source,
        }) = config
        else {
            panic!("{config:?}");
        };

        assert_eq!(failed, path);
        assert_eq!(
            source.at.map(|(line, _)| line),
            Some(at),
            "{name}: {source}"
        );
        assert!(
            !format!("{source} {source:?}").contains("FAKE-hunter2"),
            "{source}"
        );
    }

    let base = home.write("base.toml", "");
    let over = home.write("over.toml", "[accounts.a]\nport = 1\n");
    let (config, _) = load(&home.vars(&[]), &[base, over]);

    let Err(LoadError::Parse { path: None, source }) = config else {
        panic!("{config:?}");
    };

    assert_eq!(
        source,
        ParseError {
            at: None,
            message: String::from(
                "unknown field `port`, expected one of `dir`, `dirs`, `store`, `password`, `host`"
            ),
        }
    );
    assert_eq!(
        source.to_string(),
        "TOML parse error: unknown field `port`, expected one of `dir`, `dirs`, `store`, \
         `password`, `host`"
    );
}

#[test]
fn layers_of_different_types_at_one_key_are_refused() {
    let home = Home::new();
    let base = home.write("base.toml", "xs = [1]\n");
    let over = home.write("over.toml", "xs = 2\n");

    let (config, _) = load(&home.vars(&[]), &[base, over]);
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
    send(&toml::load::<Config, AppVocab>(
        io_free::io::Io::new(),
        &paths,
    ));
}

/// A `-c` path that is not UTF-8 is read at its exact path, never at its
/// lossy text, and a missing one shows lossily.
#[cfg(unix)]
#[test]
fn an_explicit_path_not_utf8_is_read_exactly() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    use io_free_hosts::fs::std::fs_path_from_std;

    let home = Home::new();
    let path = home.dir.path().join(OsStr::from_bytes(b"conf\xffig.toml"));
    fs::write(&path, "xs = [7]\n").unwrap();

    let exact = fs_path_from_std(&path);
    let (config, _) = load_exact(&home.vars(&[]), std::slice::from_ref(&exact));
    assert_eq!(config.unwrap().xs, [7]);

    let lossy = path.to_string_lossy().into_owned();
    let (config, _) = load(&home.vars(&[]), std::slice::from_ref(&lossy));
    assert!(matches!(config, Err(LoadError::Missing(_))), "{config:?}");

    let missing = home.dir.path().join(OsStr::from_bytes(b"ty\xffpo.toml"));
    let missing = fs_path_from_std(&missing);
    let (config, _) = load_exact(&home.vars(&[]), std::slice::from_ref(&missing));
    let Err(LoadError::Missing(err)) = config else {
        panic!("{config:?}");
    };
    assert_eq!(err.path, home.path("ty\u{FFFD}po.toml"));
}
