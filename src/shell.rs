//! The shell syntax a configuration value may hold: `$name`, `${name}`,
//! `${name:-default}`, `$$` for a `$`, and a leading `~`.
//!
//! [`expand`] expands a value through two lookups. [`expanded`] and
//! [`expanded_opt`] deserialize a field whose value is expanded: loaded
//! through [`toml::load`](crate::toml::load), from the variables and the
//! home directory it read through `EnvGet` and `EnvHomeGet`; read any
//! other way, as written.
//!
//! A field under `#[serde(flatten)]`, in an untagged or an internally
//! tagged enum, is buffered by serde before it is read, out of the
//! loader's sight: it is read as written.

use core::fmt;

use alloc::{borrow::ToOwned, string::String};

use serde::{
    Deserializer,
    de::{self, Visitor},
};

/// The name a marked field is asked under, which the loader recognizes.
pub(crate) const MARK: &str = "$pimalaya_config::shell::expanded";

/// Expands the variables of `raw` through `lookup`, then a leading `~`
/// through `home`.
///
/// A set variable is replaced by its value, an empty one included; an
/// unset one by the default of `${name:-default}`. An unset variable
/// without default leaves the whole value as written. A name is letters,
/// digits and `_`; `$$` is a `$`, and a `$` before anything else, or a
/// `${` never closed, stays as it is. A `~` alone or before a separator
/// becomes the home directory, and stays when there is none.
pub fn expand(
    raw: &str,
    home: impl FnOnce() -> Option<String>,
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> String {
    let Some(expanded) = expand_vars(raw, &mut lookup) else {
        return raw.to_owned();
    };

    let separator = |c: char| c == '/' || (cfg!(windows) && c == '\\');

    let Some(rest) = expanded.strip_prefix('~') else {
        return expanded;
    };

    if !rest.is_empty() && !rest.starts_with(separator) {
        return expanded;
    }

    match home() {
        Some(home) => home + rest,
        None => expanded,
    }
}

/// Deserializes a string field, expanded by the loader.
///
/// Use `#[serde(deserialize_with = "pimalaya_config::shell::expanded")]`
/// on a field of any type built from a `String`, a `PathBuf` included.
pub fn expanded<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: From<String>,
{
    let value = deserializer.deserialize_newtype_struct(MARK, ExpandedVisitor)?;
    Ok(T::from(value))
}

/// Deserializes an optional string field, as [`expanded`] does a mandatory
/// one.
///
/// Pair it with `#[serde(default)]`: serde only calls it for a present
/// key, an absent one defaulting to `None`.
pub fn expanded_opt<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: From<String>,
{
    expanded(deserializer).map(Some)
}

/// Takes the value the loader expanded, or the raw string from any other
/// deserializer.
struct ExpandedVisitor;

impl<'de> Visitor<'de> for ExpandedVisitor {
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a string")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<String, E> {
        Ok(value.to_owned())
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<String, E> {
        Ok(value)
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        d.deserialize_string(self)
    }
}

/// Expands the variables of `raw`, `None` when one is unset without
/// default.
fn expand_vars(raw: &str, lookup: &mut impl FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;

    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];

        if let Some(braced) = after.strip_prefix('{') {
            let Some(end) = braced.find('}') else {
                out.push_str("${");
                rest = braced;
                continue;
            };

            let inner = &braced[..end];

            let (name, default) = match inner.split_once(":-") {
                Some((name, default)) if !name.is_empty() => (name, Some(default)),
                _ => (inner, None),
            };

            match (lookup(name), default) {
                (Some(value), _) => out.push_str(&value),
                (None, Some(default)) => out.push_str(default),
                (None, None) => return None,
            }

            rest = &braced[end + 1..];
            continue;
        }

        let len = after
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(after.len());

        if len == 0 {
            out.push('$');
            rest = after.strip_prefix('$').unwrap_or(after);
            continue;
        }

        out.push_str(&lookup(&after[..len])?);
        rest = &after[len..];
    }

    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use serde::Deserialize;

    use crate::shell::expand;

    fn home() -> Option<String> {
        Some(String::from("/home/u"))
    }

    fn lookup(name: &str) -> Option<String> {
        match name {
            "DIR" => Some(String::from("/srv")),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn variables_and_a_leading_tilde_expand() {
        for (raw, expanded) in [
            ("$DIR/x", "/srv/x"),
            ("${DIR}x", "/srvx"),
            ("${UNSET:-/tmp}/x", "/tmp/x"),
            ("${EMPTY:-/tmp}/x", "/x"),
            ("~", "/home/u"),
            ("~/x", "/home/u/x"),
            ("a/~/x", "a/~/x"),
            ("~x", "~x"),
            ("cost $5 or $", "cost $5 or $"),
            ("${DIR", "${DIR"),
            ("$ DIR", "$ DIR"),
            ("DOMAIN$$user", "DOMAIN$user"),
            ("$$DIR", "$DIR"),
            ("$$$DIR", "$/srv"),
        ] {
            assert_eq!(expand(raw, home, lookup), expanded, "{raw}");
        }
    }

    #[test]
    fn an_unset_variable_leaves_the_whole_value_as_written() {
        for raw in ["$DIR/$UNSET", "${UNSET}", "~/$UNSET", "$$DIR/$UNSET"] {
            assert_eq!(expand(raw, home, lookup), raw);
        }

        assert_eq!(expand("~/x", || None, lookup), "~/x");
    }

    #[derive(Deserialize)]
    struct Expanded {
        #[serde(deserialize_with = "crate::shell::expanded")]
        path: String,
        #[serde(default, deserialize_with = "crate::shell::expanded_opt")]
        opt: Option<String>,
    }

    #[test]
    fn a_value_read_outside_the_loader_stays_as_written() {
        let read: Expanded = toml::from_str("path = \"~/$DIR\"\nopt = \"$DIR\"").unwrap();
        assert_eq!(read.path, "~/$DIR");
        assert_eq!(read.opt.as_deref(), Some("$DIR"));

        let read: Expanded = toml::from_str("path = \"x\"").unwrap();
        assert_eq!(read.opt, None);

        let err = toml::from_str::<Expanded>("path = 1").err().unwrap();
        assert_eq!(
            err.message(),
            "invalid type: integer `1`, expected a string"
        );
    }
}
