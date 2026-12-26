#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]

//! # pimalaya-config
//!
//! The configuration layer shared by the Pimalaya applications, I/O-free:
//! what needs the system (reading a file, an environment variable, running
//! a secret command, showing a notification) is a request of an
//! [io-free](https://github.com/pimalaya/io-free) coroutine, answered by
//! the application's catalogue (`app!`). Published for internal Pimalaya
//! usage: the API follows the needs of its consumers and may change
//! without notice.
//!
//! ## Layout
//!
//! The crate is `no_std` with `alloc`. Only the `net` feature brings `std`
//! in, for the paths its tables hold.
//!
//! The requests come from one crate per domain: `EnvGet` and `EnvHomeGet`
//! from io-env, the filesystem requests from io-fs, `ProcessExec` from
//! io-process and `NotifySend` from io-notify, each asked through its
//! `*Ask` trait.
//!
//! [`toml`] (`toml` feature) loads a project's configuration:
//! [`toml::load`] is a coroutine yielding `EnvGet` and `EnvHomeGet` for the
//! default locations and the shell-expanded fields, `FsPathMeta`,
//! `FsPathCanonicalize` and `FsFileRead` for the layers, read at their exact
//! paths, which it deep-merges (the rc file over the platform one) and
//! parses purely. A missing configuration is a
//! [`ConfigMissingError`] naming where it was looked for, and
//! [`TomlConfig::take_account`] takes the named or default account.
//!
//! [`shell`] expands `$name`, `${name}`, `${name:-default}`, `$$` and a
//! leading `~`, and its deserializers mark the fields the loader expands
//! from the environment it read.
//!
//! [`secret`] reads a [`Secret`], a literal or a command printing it, and
//! resolves it through `ProcessExec`; a [`SecretResolver`] runs each
//! command once and, filled before any session, answers every worker
//! without I/O. [`command`] reads a [`CommandConfig`], a shell line or a
//! program and its arguments, and the [`Timeout`] of a hook command.
//! [`duration`] is the serde adapter for a duration written `90` or
//! `"90d"`.
//!
//! [`notify`] reads a [`Notification`] and a [`NotificationTemplate`]
//! whose variables the caller fills, and sends one through `NotifySend`.
//!
//! [`net`] (`net` feature) reads the family's `proxy` and `tls` tables,
//! which need no network crate, so a build with no network backend parses
//! them as one with. [`net::view`] (`net-std` feature) projects them onto
//! the net view of io-net-std.
//!
//! [`sample`] (`sample` feature, for dev-dependencies) builds the variants
//! of a documented sample configuration, for a test to parse them all.
//!
//! ## Conventions
//!
//! The conventions every Pimalaya repository shares are described in
//! the org
//! [ARCHITECTURE](https://github.com/pimalaya/.github/blob/master/ARCHITECTURE.md)
//! and
//! [GUIDELINES](https://github.com/pimalaya/.github/blob/master/GUIDELINES.md).
//! As a shared toolkit crate, pimalaya-config is exempt from the strict
//! item-name prefix: the crate name and module path already namespace its
//! public items.
//!
//! [`ConfigMissingError`]: toml::ConfigMissingError
//! [`TomlConfig::take_account`]: toml::TomlConfig::take_account
//! [`Secret`]: secret::Secret
//! [`SecretResolver`]: secret::SecretResolver
//! [`CommandConfig`]: command::CommandConfig
//! [`Timeout`]: command::Timeout
//! [`Notification`]: notify::Notification
//! [`NotificationTemplate`]: notify::NotificationTemplate

extern crate alloc;
#[cfg(any(test, feature = "net"))]
extern crate std;

pub mod command;
pub mod duration;
#[cfg(feature = "net")]
pub mod net;
pub mod notify;
#[cfg(feature = "sample")]
pub mod sample;
pub mod secret;
pub mod shell;
#[cfg(feature = "toml")]
pub mod toml;
