//! TOML configuration loading, merging and account resolution.
//!
//! [`load`] is the loader, a coroutine: it reads the environment and the
//! home directory for the default locations and the shell-expanded fields
//! (`EnvGet`, `EnvHomeGet`), tells whether the first explicit path exists
//! (`FsPathMeta`) and which default layers exist and name one file
//! (`FsPathCanonicalize`), reads them (`FsFileRead`), deep-merges them and
//! parses the result, purely. A missing configuration is a
//! [`ConfigMissingError`].
//!
//! [`TomlConfig`] is what a project's configuration type tells the loader
//! (its name, its sample) and how it gives its accounts:
//! [`TomlConfig::take_account`] takes the named or default one, failing
//! with an [`AccountError`] that says how to pick one.

mod expand;

use core::{error::Error, fmt};

use alloc::{
    borrow::ToOwned,
    format,
    string::{String, ToString},
    vec::Vec,
};

use ::toml::{Value, de::Error as TomlError};
use io_env::{EnvAsk, EnvGet, EnvHomeGet};
use io_free::{io::Io, vocab::Yields};
use io_fs::{
    FsAsk, FsError,
    file::FsFileRead,
    path::{FsPath, FsPathCanonicalize, FsPathMeta},
};
use log::debug;
use serde::Deserialize;

use crate::toml::expand::{Env, EnvName, Expanding};

/// Why a configuration could not be loaded.
#[derive(Clone, Debug)]
pub enum LoadError {
    /// No configuration at the first explicit path, or at any default one.
    Missing(ConfigMissingError),
    /// No default path can be built: the host knows no home or
    /// configuration directory.
    NoDefaultPath,
    /// The first layer cannot be read.
    Read {
        /// The layer.
        path: String,
        /// Why.
        source: FsError,
    },
    /// The first layer is not UTF-8.
    Utf8(String),
    /// The configuration does not parse.
    Parse {
        /// The layer, `None` for several layers merged.
        path: Option<String>,
        /// Why, by position.
        source: ParseError,
    },
    /// Two layers hold values of different types at one key.
    Merge {
        /// The key, dotted from the root `$`.
        key: String,
        /// The type of the lower layer's value.
        base: &'static str,
        /// The type of the upper layer's value.
        other: &'static str,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(err) => err.fmt(f),
            Self::NoDefaultPath => write!(
                f,
                "Find default TOML config paths error: no home directory in the environment"
            ),
            Self::Read { path, .. } => write!(f, "Read TOML config file `{path}` error"),
            Self::Utf8(path) => write!(f, "Read TOML config file `{path}` error: not UTF-8"),
            Self::Parse {
                path: Some(path), ..
            } => write!(f, "Parse TOML config `{path}` error"),
            Self::Parse { path: None, .. } => write!(f, "Parse TOML config error"),
            Self::Merge { key, base, other } => write!(
                f,
                "Merge TOML subconfigs error: incompatible types at `{key}`, base is {base}, \
                 override is {other}"
            ),
        }
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// No configuration file where [`load`] looked for one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigMissingError {
    /// The first explicit path, or the platform's default location when
    /// none was given, so a mistyped path shows up as itself.
    pub path: String,
    /// The URL of the documented sample configuration.
    pub sample_url: &'static str,
}

impl fmt::Display for ConfigMissingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { path, sample_url } = self;
        write!(
            f,
            "No configuration found at {path}, start from the sample: {sample_url}"
        )
    }
}

impl Error for ConfigMissingError {}

/// A TOML error shown by its position and message, never by the source
/// line it points to, which may hold a secret.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseError {
    /// The line and the column, from 1, when the error points into a
    /// single file.
    pub at: Option<(usize, usize)>,
    /// What went wrong.
    pub message: String,
}

impl ParseError {
    /// Takes the position of `err` in `source`, and its message.
    fn new(err: &TomlError, source: Option<&str>) -> Self {
        let start = err.span().map(|span| span.start);
        let before = source
            .zip(start)
            .and_then(|(source, start)| source.get(..start));

        let at = before.map(|before| {
            let line_start = before.rfind('\n').map_or(0, |at| at + 1);
            let line = before.matches('\n').count() + 1;
            let column = before[line_start..].chars().count() + 1;
            (line, column)
        });

        let message = err.message().to_owned();
        Self { at, message }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at {
            Some((line, column)) => write!(
                f,
                "TOML parse error at line {line}, column {column}: {}",
                self.message
            ),
            None => write!(f, "TOML parse error: {}", self.message),
        }
    }
}

impl Error for ParseError {}

/// The account [`TomlConfig::take_account`] could not take.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccountError {
    /// No account has the requested name.
    Missing {
        /// The requested name.
        name: String,
        /// The names the configuration holds, sorted.
        names: Vec<String>,
    },
    /// No account is marked default, and none was named.
    NoDefault,
    /// Several accounts are marked default, sorted, and none was named.
    SeveralDefaults(Vec<String>),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { name, names } => {
                write!(f, "Account `{name}` not found, the configuration holds")?;

                match names.as_slice() {
                    [] => f.write_str(" no account")?,
                    names => write!(f, ": {}", names.join(", "))?,
                }

                if name == "default" {
                    f.write_str(", omit `-a` to take the account marked default")?;
                }

                Ok(())
            }
            Self::NoDefault => write!(
                f,
                "No default account found, name one with `-a <NAME>` or mark one with \
                 `default = true`"
            ),
            Self::SeveralDefaults(names) => write!(
                f,
                "Several accounts are marked default ({}), keep `default = true` on one, or \
                 name one with `-a <NAME>`",
                names.join(", ")
            ),
        }
    }
}

impl Error for AccountError {}

/// A deserializable TOML configuration exposing named accounts.
///
/// Consumers implement it on their own config type: [`load`] reads the
/// project name and the sample URL, and [`take_account`] resolves an
/// account through the two accessors.
///
/// [`take_account`]: Self::take_account
pub trait TomlConfig: for<'de> Deserialize<'de> {
    /// The per-account configuration this config holds.
    type Account;

    /// The project name, used to build the default config paths
    /// (`<project>/config.toml`, `.<project>rc`).
    fn project_name() -> &'static str;

    /// The URL of the documented sample configuration, which a
    /// [`ConfigMissingError`] points to.
    fn sample_url() -> &'static str;

    /// The name of every account, each with whether it is marked default.
    fn accounts(&self) -> impl Iterator<Item = (&str, bool)>;

    /// Takes the account registered under `name`, if any.
    fn take_named_account(&mut self, name: &str) -> Option<(String, Self::Account)>;

    /// Takes the account named `name`, or the one marked default when
    /// `name` is absent or empty. `default` is a name like any other.
    ///
    /// Fails when no account has that name, listing the ones the
    /// configuration holds, and when no account or several are marked
    /// default.
    fn take_account(
        &mut self,
        name: Option<&str>,
    ) -> Result<(String, Self::Account), AccountError> {
        let name = match name.filter(|name| !name.is_empty()) {
            Some(name) => name.to_owned(),
            None => {
                let defaults = self.accounts().filter(|(_, default)| *default);
                let mut defaults = sorted(defaults.map(|(name, _)| name));

                if defaults.len() > 1 {
                    return Err(AccountError::SeveralDefaults(defaults));
                }

                defaults.pop().ok_or(AccountError::NoDefault)?
            }
        };

        match self.take_named_account(&name) {
            Some(account) => Ok(account),
            None => {
                let names = sorted(self.accounts().map(|(name, _)| name));
                Err(AccountError::Missing { name, names })
            }
        }
    }
}

/// Loads the configuration of `T`, from `paths` when given, else from
/// every default path that exists.
///
/// The layers are deep-merged in order, each over the ones before: a
/// table merges key by key, an array is appended to, any other value
/// replaces the one below it, of the same type only. The default paths,
/// lowest first, are the platform's configuration directory
/// (`$XDG_CONFIG_HOME` or `~/.config`, `~/Library/Application Support` on
/// macOS, `%APPDATA%` on Windows) holding `<project>/config.toml`, then
/// `~/.config/<project>/config.toml`, then `~/.<project>rc`, a file named
/// twice taken once.
///
/// `paths` are read exactly as the platform spells them, a path that is not
/// UTF-8 included (io-fs-std's `fs_path_from_std` gives one from a std
/// `Path`); errors show them lossily.
///
/// Fails with [`LoadError::Missing`] when the first explicit path does
/// not exist, or when none is given and no default path exists. A later
/// explicit path that cannot be read is skipped. A field marked by
/// [`shell::expanded`](crate::shell::expanded) is expanded from the
/// environment, each variable it names read through `EnvGet` and the home
/// directory of a leading `~` through `EnvHomeGet`, a value that is not
/// valid Unicode read as unset.
pub async fn load<T, V>(io: Io<V>, paths: &[FsPath]) -> Result<T, LoadError>
where
    T: TomlConfig,
    V: Yields<EnvGet>
        + Yields<EnvHomeGet>
        + Yields<FsFileRead>
        + Yields<FsPathMeta>
        + Yields<FsPathCanonicalize>,
{
    let missing = |path: String| {
        let sample_url = T::sample_url();
        LoadError::Missing(ConfigMissingError { path, sample_url })
    };

    let layers = match paths.first() {
        Some(first) => match io.path_meta(first.clone()).await {
            Ok(_) => paths.to_vec(),
            Err(FsError::NotFound) => return Err(missing(first.to_string())),
            Err(source) => {
                let path = first.to_string();
                return Err(LoadError::Read { path, source });
            }
        },
        None => {
            let defaults = default_paths(io, T::project_name()).await;

            let Some(target) = defaults.first() else {
                return Err(LoadError::NoDefaultPath);
            };

            let mut layers = Vec::with_capacity(defaults.len());
            let mut seen = Vec::with_capacity(defaults.len());

            for path in &defaults {
                let Ok(canonical) = io.path_canonicalize(path.clone()).await else {
                    continue;
                };

                if seen.contains(&canonical) {
                    debug!("skip config layer {path}, already loaded");
                    continue;
                }

                seen.push(canonical);
                layers.push(FsPath::from(path));
            }

            if layers.is_empty() {
                return Err(missing(target.clone()));
            }

            layers
        }
    };

    let mut texts = Vec::with_capacity(layers.len());

    for (i, layer) in layers.into_iter().enumerate() {
        let path = layer.to_string();
        debug!("load config layer {path}");

        let bytes = match io.file_read(layer).await {
            Ok(bytes) => bytes,
            Err(source) if i == 0 => return Err(LoadError::Read { path, source }),
            Err(err) => {
                debug!("skip config layer {path}: {err}");
                continue;
            }
        };

        match String::from_utf8(bytes) {
            Ok(text) => texts.push((path, text)),
            Err(_) if i == 0 => return Err(LoadError::Utf8(path)),
            Err(_) => debug!("skip config layer {path}: not UTF-8"),
        }
    }

    let doc = Document::new(texts)?;
    let mut env = Env::default();

    loop {
        let config = doc.deserialize(&env);
        let missed = env.take_missed();

        if missed.is_empty() {
            return config;
        }

        for name in missed {
            let value = match &name {
                EnvName::Home => io.env_home_get().await,
                EnvName::Var(name) => io.env_get(name.clone()).await,
            };

            env.insert(name, value.ok().flatten());
        }
    }
}

/// The configuration to deserialize: one layer kept as text, so that an
/// error has its position, or several merged.
enum Document {
    One { path: String, text: String },
    Merged(Value),
}

impl Document {
    /// Parses and merges the layers, the first one at least.
    fn new(mut texts: Vec<(String, String)>) -> Result<Self, LoadError> {
        if texts.len() == 1 {
            let (path, text) = texts.remove(0);
            return Ok(Self::One { path, text });
        }

        let mut merged: Option<Value> = None;

        for (path, text) in texts {
            let value = ::toml::from_str::<Value>(&text).map_err(|err| LoadError::Parse {
                source: ParseError::new(&err, Some(&text)),
                path: Some(path),
            })?;

            merged = Some(match merged {
                Some(base) => merge(base, value, "$")?,
                None => value,
            });
        }

        Ok(Self::Merged(
            merged.unwrap_or_else(|| Value::Table(Default::default())),
        ))
    }

    /// Deserializes `T`, expanding the marked fields from `env`.
    fn deserialize<T: TomlConfig>(&self, env: &Env) -> Result<T, LoadError> {
        match self {
            Self::One { path, text } => {
                let parsed = ::toml::Deserializer::parse(text)
                    .and_then(|de| T::deserialize(Expanding::new(de, env)));

                parsed.map_err(|err| LoadError::Parse {
                    source: ParseError::new(&err, Some(text)),
                    path: Some(path.clone()),
                })
            }
            Self::Merged(value) => {
                let parsed = T::deserialize(Expanding::new(value.clone(), env));

                parsed.map_err(|err| LoadError::Parse {
                    source: ParseError::new(&err, None),
                    path: None,
                })
            }
        }
    }
}

/// The default paths, lowest precedence first, whether or not they exist;
/// the platform's first, which a first run is told about. A variable
/// that is not valid Unicode reads as unset.
async fn default_paths<V>(io: Io<V>, project: &str) -> Vec<String>
where
    V: Yields<EnvGet> + Yields<EnvHomeGet>,
{
    let home = io.env_home_get().await.ok().flatten();

    let platform = if cfg!(windows) {
        io.env_get(String::from("APPDATA")).await.ok().flatten()
    } else if cfg!(target_os = "macos") {
        home.as_deref()
            .map(|home| join(home, "Library/Application Support"))
    } else {
        let xdg = io.env_get(String::from("XDG_CONFIG_HOME")).await;
        let xdg = xdg.ok().flatten();
        let xdg = xdg.filter(|dir| dir.starts_with('/'));
        xdg.or_else(|| home.as_deref().map(|home| join(home, ".config")))
    };

    let mut paths = Vec::with_capacity(3);

    if let Some(dir) = platform.filter(|dir| !dir.is_empty()) {
        paths.push(join(&join(&dir, project), "config.toml"));
    }

    if let Some(home) = home {
        let dir = join(&join(&home, ".config"), project);
        paths.push(join(&dir, "config.toml"));
        paths.push(join(&home, &format!(".{project}rc")));
    }

    paths
}

/// `name` under the directory `dir`.
fn join(dir: &str, name: &str) -> String {
    let separator = if cfg!(windows) { '\\' } else { '/' };

    if dir.ends_with(['/', separator]) {
        format!("{dir}{name}")
    } else {
        format!("{dir}{separator}{name}")
    }
}

/// Deep-merges `other` into `base`, at the dotted `key` for errors.
fn merge(base: Value, other: Value, key: &str) -> Result<Value, LoadError> {
    match (base, other) {
        (Value::Table(mut base), Value::Table(other)) => {
            for (name, other) in other {
                let merged = match base.remove(&name) {
                    Some(base) => merge(base, other, &format!("{key}.{name}"))?,
                    None => other,
                };
                base.insert(name, merged);
            }
            Ok(Value::Table(base))
        }
        (Value::Array(mut base), Value::Array(other)) => {
            base.extend(other);
            Ok(Value::Array(base))
        }
        (base, other) if base.same_type(&other) => Ok(other),
        (base, other) => Err(LoadError::Merge {
            key: key.to_string(),
            base: base.type_str(),
            other: other.type_str(),
        }),
    }
}

/// The account names, owned and sorted: a configuration's accounts sit
/// in a map whose order may change from run to run.
fn sorted<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = names.map(String::from).collect();
    names.sort_unstable();
    names
}

#[cfg(test)]
mod tests {
    use core::pin::pin;

    use alloc::{
        borrow::ToOwned,
        collections::BTreeMap,
        format,
        string::{String, ToString},
        vec::Vec,
    };

    use io_env::{EnvGet, EnvGetError, EnvHomeGet};
    use io_free::{
        buffer::ReadBuffer,
        io::Io,
        pump::{Pump, PumpState},
        vocab,
    };
    use io_fs::{
        FsError,
        file::FsFileRead,
        path::{FsKind, FsMeta, FsPath, FsPathCanonicalize, FsPathMeta},
    };
    use secrecy::ExposeSecret;
    use serde::Deserialize;
    use toml::Value;

    use crate::{
        secret::Secret,
        toml::{
            AccountError, ConfigMissingError, Document, LoadError, ParseError, TomlConfig,
            expand::Env, join, load, merge,
        },
    };

    fn doc(s: &str) -> Value {
        toml::from_str(s).unwrap()
    }

    fn merged(base: &str, other: &str) -> Result<Value, String> {
        merge(doc(base), doc(other), "$").map_err(|err| err.to_string())
    }

    #[test]
    fn scalars_override_and_missing_keys_are_added() {
        let got = merged("a = 1\nkeep = true\n", "a = 2\nadded = \"x\"\n").unwrap();
        assert_eq!(got, doc("a = 2\nkeep = true\nadded = \"x\"\n"));
    }

    #[test]
    fn arrays_are_concatenated() {
        let got = merged("xs = [1, 2]\n", "xs = [3]\n").unwrap();
        assert_eq!(got, doc("xs = [1, 2, 3]\n"));
    }

    #[test]
    fn tables_are_merged_recursively() {
        let got = merged("[t]\na = 1\nb = 2\n", "[t]\nb = 3\nc = 4\n").unwrap();
        assert_eq!(got, doc("[t]\na = 1\nb = 3\nc = 4\n"));
    }

    #[test]
    fn incompatible_types_are_an_error() {
        let err = merged("[t]\na = 1\n", "[t]\na = \"x\"\n").unwrap_err();
        assert_eq!(
            err,
            "Merge TOML subconfigs error: incompatible types at `$.t.a`, base is integer, \
             override is string"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_is_joined_once() {
        assert_eq!(join("/home/u", ".config"), "/home/u/.config");
        assert_eq!(join("/home/u/", ".config"), "/home/u/.config");
    }

    /// Accounts as a project holds them, in a map.
    #[derive(Debug, Deserialize)]
    struct Accounts {
        accounts: BTreeMap<String, Account>,
    }

    #[derive(Debug, Deserialize)]
    struct Account {
        #[serde(default)]
        default: bool,
    }

    impl TomlConfig for Accounts {
        type Account = Account;

        fn project_name() -> &'static str {
            "test"
        }

        fn sample_url() -> &'static str {
            "https://example.org/config.sample.toml"
        }

        fn accounts(&self) -> impl Iterator<Item = (&str, bool)> {
            let accounts = self.accounts.iter();
            accounts.map(|(name, account)| (name.as_str(), account.default))
        }

        fn take_named_account(&mut self, name: &str) -> Option<(String, Self::Account)> {
            self.accounts.remove_entry(name)
        }
    }

    fn accounts(toml: &str) -> Accounts {
        toml::from_str(toml).unwrap()
    }

    #[test]
    fn a_named_account_is_taken_whether_default_or_not() {
        let toml = "[accounts.a]\n[accounts.b]\ndefault = true\n";

        for name in ["a", "b"] {
            let (taken, _) = accounts(toml).take_account(Some(name)).unwrap();
            assert_eq!(taken, name);
        }
    }

    #[test]
    fn no_name_and_an_empty_one_take_the_default_account() {
        let toml = "[accounts.a]\n[accounts.b]\ndefault = true\n";

        for name in [None, Some("")] {
            let (taken, _) = accounts(toml).take_account(name).unwrap();
            assert_eq!(taken, "b", "{name:?}");
        }
    }

    /// `default` once meant the account marked default, which made an
    /// account of that name unreachable whenever another one was marked.
    #[test]
    fn default_is_a_name_like_any_other() {
        let toml = "[accounts.default]\n[accounts.b]\ndefault = true\n";
        let (taken, _) = accounts(toml).take_account(Some("default")).unwrap();
        assert_eq!(taken, "default");

        let err = accounts("[accounts.b]\ndefault = true\n")
            .take_account(Some("default"))
            .unwrap_err();

        assert!(matches!(&err, AccountError::Missing { name, .. } if name == "default"));
        assert_eq!(
            err.to_string(),
            "Account `default` not found, the configuration holds: b, omit `-a` to take \
             the account marked default",
        );
    }

    #[test]
    fn an_unknown_account_lists_the_ones_held_sorted() {
        let err = accounts("[accounts.c]\n[accounts.a]\n[accounts.b]\n")
            .take_account(Some("x"))
            .unwrap_err();

        assert_eq!(
            err.to_string(),
            "Account `x` not found, the configuration holds: a, b, c",
        );

        let err = accounts("[accounts]\n")
            .take_account(Some("x"))
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Account `x` not found, the configuration holds no account",
        );
    }

    #[test]
    fn no_default_account_names_both_ways_to_pick_one() {
        let err = accounts("[accounts.a]\n").take_account(None).unwrap_err();

        assert_eq!(err, AccountError::NoDefault);
        assert_eq!(
            err.to_string(),
            "No default account found, name one with `-a <NAME>` or mark one with `default = true`",
        );
    }

    #[test]
    fn several_defaults_are_refused_naming_them_sorted() {
        let mut config =
            accounts("[accounts.c]\ndefault = true\n[accounts.b]\n[accounts.a]\ndefault = true\n");

        let err = config.take_account(None).unwrap_err();

        assert_eq!(
            err,
            AccountError::SeveralDefaults(["a", "c"].map(str::to_owned).to_vec())
        );
        assert_eq!(
            err.to_string(),
            "Several accounts are marked default (a, c), keep `default = true` on one, \
             or name one with `-a <NAME>`",
        );
        assert_eq!(config.accounts.len(), 3);
    }

    vocab! {
        Test, TestYield, TestOutput {
            Env(EnvGet),
            Home(EnvHomeGet),
            Meta(FsPathMeta),
            Canonicalize(FsPathCanonicalize),
            Read(FsFileRead),
        }
    }

    const SAMPLE_URL: &str = "https://example.org/config.sample.toml";

    /// A configuration of several layers, its accounts holding fields
    /// expanded by the loader.
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Layered {
        #[serde(default)]
        xs: Vec<i64>,
        #[serde(default)]
        accounts: BTreeMap<String, LayeredAccount>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LayeredAccount {
        #[serde(default, deserialize_with = "crate::shell::expanded_opt")]
        dir: Option<String>,
        #[serde(default)]
        dirs: Vec<Expanded>,
        store: Option<Store>,
        password: Option<Secret>,
        host: Option<String>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Expanded(#[serde(deserialize_with = "crate::shell::expanded")] String);

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(rename_all = "kebab-case")]
    enum Store {
        Maildir {
            #[serde(deserialize_with = "crate::shell::expanded")]
            root: String,
        },
    }

    impl TomlConfig for Layered {
        type Account = LayeredAccount;

        fn project_name() -> &'static str {
            "test"
        }

        fn sample_url() -> &'static str {
            SAMPLE_URL
        }

        fn accounts(&self) -> impl Iterator<Item = (&str, bool)> {
            self.accounts.keys().map(|name| (name.as_str(), false))
        }

        fn take_named_account(&mut self, name: &str) -> Option<(String, LayeredAccount)> {
            self.accounts.remove_entry(name)
        }
    }

    /// What the loader's host holds: the home directory, variables, the
    /// canonical path of each path that exists, and the files, `None` for one
    /// that cannot be read.
    #[derive(Default)]
    struct Host {
        home: Option<String>,
        vars: BTreeMap<String, Result<String, EnvGetError>>,
        canonical: BTreeMap<String, String>,
        files: BTreeMap<String, Option<Vec<u8>>>,
    }

    impl Host {
        fn home(mut self, path: &str) -> Self {
            self.home = Some(path.to_owned());
            self
        }

        fn var(mut self, name: &str, value: &str) -> Self {
            self.vars.insert(name.to_owned(), Ok(value.to_owned()));
            self
        }

        fn file(self, path: &str, text: &str) -> Self {
            self.bytes(path, Some(text.as_bytes()))
        }

        fn bytes(mut self, path: &str, bytes: Option<&[u8]>) -> Self {
            self.canonical.insert(path.to_owned(), path.to_owned());
            self.files
                .insert(path.to_owned(), bytes.map(<[u8]>::to_vec));
            self
        }

        /// `path` naming the file at `target`.
        fn link(mut self, path: &str, target: &str) -> Self {
            self.canonical.insert(path.to_owned(), target.to_owned());
            self
        }
    }

    /// A request of the loader, as its host saw it.
    #[derive(Debug, Eq, PartialEq)]
    enum Asked {
        Env(String),
        Home,
        Meta(String),
        Canonicalize(String),
        Read(String),
    }

    /// Runs `load` on `paths`, answering each request from `host`, and
    /// returns its output with the requests it made.
    fn run(host: &Host, paths: &[&str]) -> (Result<Layered, LoadError>, Vec<Asked>) {
        let paths: Vec<FsPath> = paths.iter().map(|path| FsPath::from(*path)).collect();
        let coroutine = pin!(load::<Layered, Test>(Io::new(), &paths));
        let mut pump = Pump::<Test, _, _>::new(coroutine, ReadBuffer::new(1, 1));
        let mut asked = Vec::new();

        let output = loop {
            let (request, answer) = match pump.resume() {
                PumpState::Yielded { request, answer } => (request, answer),
                PumpState::Complete(output) => break output,
            };

            let reply = match request {
                TestYield::Env(name) => {
                    let value = host.vars.get(&name).cloned().transpose();
                    asked.push(Asked::Env(name));
                    TestOutput::Env(value)
                }
                TestYield::Home(()) => {
                    asked.push(Asked::Home);
                    TestOutput::Home(Ok(host.home.clone()))
                }
                TestYield::Meta(path) => {
                    let path = path.to_string();
                    let meta = match host.files.contains_key(&path) {
                        true => Ok(file_meta()),
                        false => Err(FsError::NotFound),
                    };
                    asked.push(Asked::Meta(path));
                    TestOutput::Meta(meta)
                }
                TestYield::Canonicalize(path) => {
                    let canonical = host.canonical.get(&path).cloned();
                    asked.push(Asked::Canonicalize(path));
                    TestOutput::Canonicalize(canonical.ok_or(FsError::NotFound))
                }
                TestYield::Read(path) => {
                    let path = path.to_string();
                    let bytes = match host.files.get(&path) {
                        Some(Some(bytes)) => Ok(bytes.clone()),
                        Some(None) => Err(FsError::PermissionDenied),
                        None => Err(FsError::NotFound),
                    };
                    asked.push(Asked::Read(path));
                    TestOutput::Read(bytes)
                }
            };

            answer.reply(reply);
        };

        (output, asked)
    }

    fn file_meta() -> FsMeta {
        FsMeta {
            kind: FsKind::File,
            len: 0,
            modified: None,
            inode: 0,
        }
    }

    /// The names of the variables the loader asked, in order.
    fn vars(asked: &[Asked]) -> Vec<&str> {
        let names = asked.iter().filter_map(|asked| match asked {
            Asked::Env(name) => Some(name.as_str()),
            _ => None,
        });
        names.collect()
    }

    /// The files the loader read, in order.
    fn reads(asked: &[Asked]) -> Vec<&str> {
        let paths = asked.iter().filter_map(|asked| match asked {
            Asked::Read(path) => Some(path.as_str()),
            _ => None,
        });
        paths.collect()
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_rc_file_layers_over_the_platform_one() {
        let host = Host::default()
            .home("/home/u")
            .var("XDG_CONFIG_HOME", "/xdg")
            .file(
                "/xdg/test/config.toml",
                "xs = [1]\n[accounts.a]\nhost = \"x\"\n[accounts.b]\n",
            )
            .file(
                "/home/u/.testrc",
                "xs = [2]\n[accounts.a]\nhost = \"y\"\n[accounts.c]\n",
            );

        let (config, asked) = run(&host, &[]);
        let config = config.unwrap();

        assert_eq!(config.xs, [1, 2]);
        assert_eq!(config.accounts["a"].host.as_deref(), Some("y"));
        assert!(config.accounts.contains_key("b") && config.accounts.contains_key("c"));
        assert_eq!(
            asked,
            [
                Asked::Home,
                Asked::Env(String::from("XDG_CONFIG_HOME")),
                Asked::Canonicalize(String::from("/xdg/test/config.toml")),
                Asked::Canonicalize(String::from("/home/u/.config/test/config.toml")),
                Asked::Canonicalize(String::from("/home/u/.testrc")),
                Asked::Read(String::from("/xdg/test/config.toml")),
                Asked::Read(String::from("/home/u/.testrc")),
            ]
        );
    }

    /// `XDG_CONFIG_HOME` unset makes the platform path `~/.config`, the second
    /// default path, and the rc file links to it: one file, read once.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_file_named_twice_is_one_layer() {
        let config = "/home/u/.config/test/config.toml";
        let host = Host::default()
            .home("/home/u")
            .file(config, "xs = [1]\n")
            .link("/home/u/.testrc", config);

        let (loaded, asked) = run(&host, &[]);

        assert_eq!(loaded.unwrap().xs, [1]);
        assert_eq!(reads(&asked), [config]);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_first_run_is_a_configuration_missing_at_the_platform_path() {
        let host = Host::default()
            .home("/home/u")
            .var("XDG_CONFIG_HOME", "/xdg");

        let (config, asked) = run(&host, &[]);

        let Err(LoadError::Missing(missing)) = config else {
            panic!("{config:?}");
        };
        assert_eq!(
            missing,
            ConfigMissingError {
                path: String::from("/xdg/test/config.toml"),
                sample_url: SAMPLE_URL,
            }
        );
        assert_eq!(vars(&asked), ["XDG_CONFIG_HOME"]);
        assert!(reads(&asked).is_empty());
    }

    #[test]
    fn no_home_is_no_default_path() {
        let (config, asked) = run(&Host::default(), &[]);

        assert!(
            matches!(config, Err(LoadError::NoDefaultPath)),
            "{config:?}"
        );
        assert!(
            asked
                .iter()
                .all(|asked| matches!(asked, Asked::Env(_) | Asked::Home))
        );
    }

    /// A mistyped `-c` path shows up as itself, not as a first run, and asks
    /// no variable; a later one is skipped.
    #[test]
    fn an_explicit_path_wins_over_both_defaults() {
        let host = Host::default()
            .home("/home/u")
            .file("/home/u/.testrc", "xs = [9]\n")
            .file("/base.toml", "xs = [1]\n");

        let (config, asked) = run(&host, &["/typo.toml"]);

        assert_eq!(
            config.unwrap_err().to_string(),
            format!("No configuration found at /typo.toml, start from the sample: {SAMPLE_URL}")
        );
        assert_eq!(asked, [Asked::Meta(String::from("/typo.toml"))]);

        let (config, asked) = run(&host, &["/base.toml", "/typo.toml"]);

        assert_eq!(config.unwrap().xs, [1]);
        assert_eq!(reads(&asked), ["/base.toml", "/typo.toml"]);
        assert!(vars(&asked).is_empty() && !asked.contains(&Asked::Home));
    }

    /// The loader reads the variables the marked fields name, and only them: a
    /// secret holding a `$` is never looked up.
    #[cfg(unix)]
    #[test]
    fn a_marked_field_is_expanded_from_the_environment_read() {
        let host = Host::default()
            .home("/home/u")
            .var("DIR", "/srv")
            .var("EMPTY", "")
            .file(
                "/config.toml",
                r#"
[accounts.a]
dir = "~/mail"
dirs = ["$DIR/x", "${UNSET:-/tmp}/y", "$UNSET/z", "${EMPTY:-e}"]
store.maildir.root = "${DIR}/root"
password.raw = "pa$$word$SECRET"
"#,
            );

        let (config, asked) = run(&host, &["/config.toml"]);
        let (_, account) = config.unwrap().take_account(Some("a")).unwrap();

        assert_eq!(account.dir.as_deref(), Some("/home/u/mail"));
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

        let mut names = vars(&asked);
        names.sort_unstable();
        assert_eq!(names, ["DIR", "EMPTY", "UNSET"]);
        assert_eq!(
            asked.iter().filter(|asked| **asked == Asked::Home).count(),
            1
        );
    }

    /// `~` is the home directory the host knows, `$HOME` the variable alone:
    /// a service has the one without the other.
    #[test]
    fn a_tilde_is_the_home_directory_whatever_the_variables() {
        let text = "[accounts.a]\ndirs = [\"~/x\", \"$HOME/x\"]\n";
        let host = Host::default().home("/home/u").file("/config.toml", text);

        let (config, _) = run(&host, &["/config.toml"]);
        let account = &config.unwrap().accounts["a"];

        assert_eq!(
            account.dirs,
            ["/home/u/x", "$HOME/x"].map(|dir| Expanded(dir.into()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn merged_layers_are_expanded_too() {
        let host = Host::default()
            .home("/home/u")
            .var("DIR", "/srv")
            .file("/base.toml", "[accounts.a]\ndir = \"$DIR/a\"\n")
            .file("/over.toml", "[accounts.a]\ndirs = [\"~\"]\n");

        let (config, _) = run(&host, &["/base.toml", "/over.toml"]);
        let account = &config.unwrap().accounts["a"];

        assert_eq!(account.dir.as_deref(), Some("/srv/a"));
        assert_eq!(account.dirs, [Expanded(String::from("/home/u"))]);
    }

    /// A variable set to a value that is not valid Unicode reads as unset.
    #[test]
    fn a_variable_not_unicode_is_unset() {
        let mut host = Host::default().file(
            "/config.toml",
            "[accounts.a]\ndirs = [\"${BAD:-fallback}\", \"$BAD/x\"]\n",
        );
        host.vars
            .insert(String::from("BAD"), Err(EnvGetError::NotUnicode));

        let (config, asked) = run(&host, &["/config.toml"]);
        let account = &config.unwrap().accounts["a"];

        assert_eq!(
            account.dirs,
            [
                Expanded(String::from("fallback")),
                Expanded(String::from("$BAD/x"))
            ]
        );
        assert_eq!(vars(&asked), ["BAD"]);
    }

    /// Only the first layer must be read: a later one that cannot be read, or
    /// is not UTF-8, is skipped.
    #[test]
    fn a_later_layer_that_cannot_be_read_is_skipped() {
        let host = Host::default()
            .file("/base.toml", "xs = [1]\n")
            .bytes("/locked.toml", None)
            .bytes("/binary.toml", Some(&[0xff, 0xfe]))
            .file("/over.toml", "xs = [2]\n");

        let paths = ["/base.toml", "/locked.toml", "/binary.toml", "/over.toml"];
        let (config, asked) = run(&host, &paths);

        assert_eq!(config.unwrap().xs, [1, 2]);
        assert_eq!(reads(&asked), paths);
    }

    /// Parses `layers`, each a path and its text, as the loader does once it
    /// read them, with no variable read.
    fn parse(layers: &[(&str, &str)]) -> Result<Layered, LoadError> {
        let layers = layers.iter();
        let texts = layers.map(|(path, text)| (path.to_string(), text.to_string()));
        Document::new(texts.collect())?.deserialize(&Env::default())
    }

    #[test]
    fn a_parse_error_shows_its_position_never_its_line() {
        for (path, text, at) in [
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
            let config = parse(&[(path, text)]);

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
                "{path}: {source}"
            );
            assert!(
                !format!("{source} {source:?}").contains("FAKE-hunter2"),
                "{source}"
            );
        }

        let config = parse(&[("base.toml", ""), ("over.toml", "[accounts.a]\nport = 1\n")]);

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
}
