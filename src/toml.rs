//! TOML configuration loading, merging and account resolution.
//!
//! [`load`] is the loader, a coroutine: it reads the environment for the
//! default locations and the shell-expanded fields (`EnvGet`), tells whether
//! the first explicit path exists (`FsPathMeta`) and which default layers
//! exist and name one file (`FsPathCanonicalize`), reads them
//! (`FsFileRead`), deep-merges them and parses the result, purely. A
//! missing configuration is a [`ConfigMissingError`].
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
use io_free::{
    env::EnvGet,
    fs::{
        FsError,
        file::FsFileRead,
        path::{FsPath, FsPathCanonicalize, FsPathMeta},
    },
    io::Io,
    vocab::Yields,
};
use log::debug;
use serde::Deserialize;

use crate::{
    shell::HOME,
    toml::expand::{Env, Expanding},
};

/// Why a configuration could not be loaded.
#[derive(Clone, Debug)]
pub enum LoadError {
    /// No configuration at the first explicit path, or at any default one.
    Missing(ConfigMissingError),
    /// No default path can be built: the environment names no home or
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
/// UTF-8 included (io-free-hosts' `fs_path_from_std` gives one from a std
/// `Path`); errors show them lossily.
///
/// Fails with [`LoadError::Missing`] when the first explicit path does
/// not exist, or when none is given and no default path exists. A later
/// explicit path that cannot be read is skipped. A field marked by
/// [`shell::expanded`](crate::shell::expanded) is expanded from the
/// environment, each variable it names read through `EnvGet`, a value that
/// is not valid Unicode read as unset.
pub async fn load<T, V>(io: Io<V>, paths: &[FsPath]) -> Result<T, LoadError>
where
    T: TomlConfig,
    V: Yields<EnvGet> + Yields<FsFileRead> + Yields<FsPathMeta> + Yields<FsPathCanonicalize>,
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
            let value = io.env_get(name.clone()).await.ok().flatten();
            env.insert(name, value);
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
async fn default_paths<V: Yields<EnvGet>>(io: Io<V>, project: &str) -> Vec<String> {
    let home = io
        .env_get(HOME.to_owned())
        .await
        .ok()
        .flatten()
        .filter(|home| !home.is_empty());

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
    use alloc::{
        borrow::ToOwned,
        collections::BTreeMap,
        string::{String, ToString},
    };

    use serde::Deserialize;
    use toml::Value;

    use crate::toml::{AccountError, TomlConfig, join, merge};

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
}
