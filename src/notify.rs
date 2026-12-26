//! Desktop notifications a configuration holds.
//!
//! [`Notification`] reads from a table carrying the two fields every
//! notification daemon renders, and is sent through io-notify's
//! `NotifySend` ([`Notification::send`]), whichever host the application
//! answers it with:
//!
//! ```toml
//! notify = { summary = "Comodoro", body = "Work started!" }
//! ```
//!
//! The summary is required and cannot be blank, since a notification
//! without one has nothing to show. The body is optional and defaults
//! to empty. Serialization mirrors the shape, and omits an empty body.
//!
//! A notification holding variables is a [`NotificationTemplate`], read
//! from the same table. It expands the shell's syntax (`$name`, `${name}`,
//! `${name:-default}`, `$$`), so a hook's notification and its command
//! spell a variable alike; which variables exist stays the caller's
//! business, answered by the lookup it renders with. Pimalaya products
//! name them in camelCase, as their `--json` keys (guideline cli-008).

use core::{error::Error, fmt};

use alloc::{borrow::ToOwned, format, string::String, vec::Vec};

use io_free::{io::Io, vocab::Yields};
use io_notify::{NotifyAsk, NotifySend, NotifySendError, NotifySendParams};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

/// Whether the platform's notification daemon reads Pango markup, as the
/// XDG specification lets it, in the body and, through its format, in the
/// summary.
const MARKUP: bool = cfg!(all(unix, not(target_os = "macos")));

/// Why a template cannot be built, checked or rendered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationTemplateError {
    /// The summary is blank, leaving the notification nothing to show.
    EmptySummary,
    /// A variable the caller does not know.
    UnknownVariable(String),
    /// A `${...}` form other than `${name}` and `${name:-default}`.
    InvalidVariable(String),
}

impl fmt::Display for NotificationTemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySummary => write!(f, "Notification summary is empty"),
            Self::UnknownVariable(name) => write!(f, "Unknown notification variable `{name}`"),
            Self::InvalidVariable(form) => write!(
                f,
                "Invalid notification variable `{form}`, expected `$name`, `${{name}}` or `${{name:-default}}`"
            ),
        }
    }
}

impl Error for NotificationTemplateError {}

/// A desktop notification: its summary over its body, and the sound it
/// asks.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Notification {
    /// The one-line summary, the notification's title.
    pub summary: String,
    /// The text under it, empty for none.
    pub body: String,
    /// The sound played with it, a name of the freedesktop sound naming
    /// specification such as `alarm-clock-elapsed`, set by the caller (an
    /// `AUDIO` alarm), never read from a configuration; `None` for the
    /// service's own choice.
    pub sound_name: Option<String>,
}

impl Notification {
    /// Sends the notification through `NotifySend`.
    pub async fn send<V>(self, io: Io<V>) -> Result<(), NotifySendError>
    where
        V: Yields<NotifySend>,
    {
        let Self {
            summary,
            body,
            sound_name,
        } = self;

        let params = NotifySendParams {
            summary,
            body,
            sound_name,
        };

        io.notify_send(params).await
    }
}

/// Reads a summary, not blank, and a body; refuses any other key.
impl<'de> Deserialize<'de> for Notification {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let NotificationFields { summary, body } = NotificationFields::deserialize(deserializer)?;

        if summary.trim().is_empty() {
            return Err(D::Error::custom("notification summary is empty"));
        }

        let sound_name = None;
        Ok(Self {
            summary,
            body,
            sound_name,
        })
    }
}

/// Writes the summary, and the body when there is one.
impl Serialize for Notification {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        NotificationFields {
            summary: self.summary.clone(),
            body: self.body.clone(),
        }
        .serialize(serializer)
    }
}

/// A notification whose summary and body hold variables, read from the
/// table a [`Notification`] reads and rendered when it is shown.
///
/// Variables take the shell's syntax: `$name`, `${name}`, and
/// `${name:-default}`, the default replacing an empty value; `$$` writes
/// a `$`, and a `$` before anything else stays as it is. Which names
/// exist is the caller's business: [`render`](Self::render) asks its
/// lookup for each, and [`check`](Self::check) tests them against the
/// names a caller declares, so a configuration naming an unknown one is
/// refused when it is read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationTemplate {
    summary: String,
    body: String,
}

impl NotificationTemplate {
    /// Builds a template, refusing a blank summary and a malformed
    /// variable.
    pub fn new(
        summary: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<Self, NotificationTemplateError> {
        let summary = summary.into();
        let body = body.into();

        if summary.trim().is_empty() {
            return Err(NotificationTemplateError::EmptySummary);
        }

        parse(&summary)?;
        parse(&body)?;

        Ok(Self { summary, body })
    }

    /// The summary, as written.
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// The body, as written.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Fails naming the first variable `known` refuses, without asking
    /// for any value.
    pub fn check(&self, known: impl Fn(&str) -> bool) -> Result<(), NotificationTemplateError> {
        for text in [&self.summary, &self.body] {
            for segment in parse(text)? {
                if let Segment::Var { name, .. } = segment
                    && !known(name)
                {
                    return Err(NotificationTemplateError::UnknownVariable(name.to_owned()));
                }
            }
        }

        Ok(())
    }

    /// Expands the variables through `lookup` into a ready notification.
    ///
    /// `lookup` answers a name's value, an empty one for a name it knows
    /// but cannot fill, and `None` for a name it does not know, which
    /// fails the render.
    ///
    /// A value, never the template's own text, loses its control
    /// characters and, where the daemon reads markup, has it escaped.
    pub fn render(
        &self,
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> Result<Notification, NotificationTemplateError> {
        let summary = expand(&self.summary, &mut lookup)?;
        let body = expand(&self.body, &mut lookup)?;

        let sound_name = None;

        Ok(Notification {
            summary,
            body,
            sound_name,
        })
    }
}

impl<'de> Deserialize<'de> for NotificationTemplate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = NotificationFields::deserialize(deserializer)?;
        Self::new(fields.summary, fields.body).map_err(D::Error::custom)
    }
}

impl Serialize for NotificationTemplate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        NotificationFields {
            summary: self.summary.clone(),
            body: self.body.clone(),
        }
        .serialize(serializer)
    }
}

/// The fields a configuration writes, which is the portable subset of
/// what a notification carries: everything else is either
/// platform-specific (the hints) or better left to the host (the appname).
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct NotificationFields {
    summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    body: String,
}

/// A piece of a template: text kept as it is, or a variable.
enum Segment<'a> {
    Text(&'a str),
    Var {
        name: &'a str,
        default: Option<&'a str>,
    },
}

/// Splits a template into its text and its variables.
fn parse(text: &str) -> Result<Vec<Segment<'_>>, NotificationTemplateError> {
    let mut segments = Vec::new();
    let mut rest = text;

    while let Some(at) = rest.find('$') {
        if at > 0 {
            segments.push(Segment::Text(&rest[..at]));
        }

        let after = &rest[at + 1..];

        if let Some(tail) = after.strip_prefix('$') {
            segments.push(Segment::Text("$"));
            rest = tail;
            continue;
        }

        if let Some(braced) = after.strip_prefix('{') {
            let Some(end) = braced.find('}') else {
                return Err(NotificationTemplateError::InvalidVariable(
                    rest[at..].to_owned(),
                ));
            };

            let inner = &braced[..end];

            let (name, default) = match inner.split_once(":-") {
                Some((name, default)) => (name, Some(default)),
                None => (inner, None),
            };

            if name_len(name) != name.len() || name.is_empty() {
                return Err(NotificationTemplateError::InvalidVariable(format!(
                    "${{{inner}}}"
                )));
            }

            segments.push(Segment::Var { name, default });
            rest = &braced[end + 1..];
            continue;
        }

        let len = name_len(after);

        if len == 0 {
            segments.push(Segment::Text("$"));
        } else {
            segments.push(Segment::Var {
                name: &after[..len],
                default: None,
            });
        }

        rest = &after[len..];
    }

    if !rest.is_empty() {
        segments.push(Segment::Text(rest));
    }

    Ok(segments)
}

/// The length of the shell variable name `text` starts with, zero when
/// it starts with none.
fn name_len(text: &str) -> usize {
    let bytes = text.as_bytes();

    match bytes.first() {
        Some(b) if b.is_ascii_alphabetic() || *b == b'_' => bytes
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count(),
        _ => 0,
    }
}

/// Expands the variables of `text` through `lookup`.
fn expand(
    text: &str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
) -> Result<String, NotificationTemplateError> {
    let mut out = String::with_capacity(text.len());

    for segment in parse(text)? {
        match segment {
            Segment::Text(text) => out.push_str(text),
            Segment::Var { name, default } => {
                let Some(value) = lookup(name) else {
                    return Err(NotificationTemplateError::UnknownVariable(name.to_owned()));
                };

                match default {
                    Some(default) if value.is_empty() => out.push_str(default),
                    _ => push_value(&mut out, &value),
                }
            }
        }
    }

    Ok(out)
}

/// Appends a value a lookup answered, escaped where the daemon reads
/// markup, a line break or a tab read as a space, and other control and
/// bidirectional override characters dropped.
fn push_value(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '\n' | '\r' | '\t' => out.push(' '),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            '&' if MARKUP => out.push_str("&amp;"),
            '<' if MARKUP => out.push_str("&lt;"),
            '>' if MARKUP => out.push_str("&gt;"),
            '"' if MARKUP => out.push_str("&quot;"),
            '\'' if MARKUP => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::{future::Future, pin::pin};

    use alloc::{format, string::String, vec::Vec};

    use io_free::{
        buffer::ReadBuffer,
        io::Io,
        pump::{Pump, PumpState},
        vocab,
    };
    use io_notify::{NotifySend, NotifySendError, NotifySendParams};
    use serde::{Deserialize, Serialize};

    use crate::notify::{Notification, NotificationTemplate, NotificationTemplateError};

    vocab! {
        Test, TestYield, TestOutput {
            Send(NotifySend),
        }
    }

    /// Runs `coroutine`, answering each notification with `reply`, and
    /// returns its output with the notifications it sent.
    fn run<F: Future>(
        coroutine: F,
        mut reply: impl FnMut() -> Result<(), NotifySendError>,
    ) -> (F::Output, Vec<NotifySendParams>) {
        let coroutine = pin!(coroutine);
        let mut pump = Pump::<Test, _, _>::new(coroutine, ReadBuffer::new(1, 1));
        let mut sent = Vec::new();

        let output = loop {
            match pump.resume() {
                PumpState::Yielded {
                    request: TestYield::Send(params),
                    answer,
                } => {
                    answer.reply(TestOutput::Send(reply()));
                    sent.push(params);
                }
                PumpState::Complete(output) => break output,
            }
        };

        (output, sent)
    }

    #[test]
    fn a_rendered_template_is_sent_as_one_notification() {
        let template =
            NotificationTemplate::new("New mail from $sender", "${subject:-none}").unwrap();
        let notification = template
            .render(|name| {
                (name == "sender")
                    .then(|| String::from("Alice"))
                    .or(Some(String::new()))
            })
            .unwrap();

        let (output, sent) = run(notification.send(Io::<Test>::new()), || Ok(()));

        assert!(output.is_ok());
        assert_eq!(
            sent,
            [NotifySendParams {
                summary: String::from("New mail from Alice"),
                body: String::from("none"),
                sound_name: None,
            }]
        );
    }

    #[test]
    fn no_notification_service_is_the_hosts_answer() {
        let notification = Notification {
            summary: String::from("Comodoro"),
            body: String::new(),
            sound_name: None,
        };

        let (output, sent) = run(notification.send(Io::<Test>::new()), || {
            Err(NotifySendError::Unavailable)
        });

        assert!(
            matches!(output, Err(NotifySendError::Unavailable)),
            "{output:?}"
        );
        assert_eq!(sent.len(), 1);
    }

    /// The sound an alarm asks is sent with the rest.
    #[test]
    fn a_sound_name_is_sent_with_the_notification() {
        let template = NotificationTemplate::new("Alarm", "$summary").unwrap();
        let mut notification = template
            .render(|name| (name == "summary").then(|| String::from("Standup")))
            .unwrap();

        assert_eq!(notification.sound_name, None);
        notification.sound_name = Some(String::from("alarm-clock-elapsed"));

        let (output, sent) = run(notification.send(Io::<Test>::new()), || Ok(()));

        assert!(output.is_ok());
        assert_eq!(
            sent,
            [NotifySendParams {
                summary: String::from("Alarm"),
                body: String::from("Standup"),
                sound_name: Some(String::from("alarm-clock-elapsed")),
            }]
        );
    }

    #[derive(Debug, Deserialize, Serialize)]
    struct TemplateHook {
        notify: NotificationTemplate,
    }

    #[derive(Debug, Deserialize, Serialize)]
    struct Hook {
        notify: Notification,
    }

    #[test]
    fn a_summary_and_a_body_round_trip() {
        let written = r#"notify = { summary = "Comodoro", body = "Work started!" }"#;
        let hook: Hook = toml::from_str(written).unwrap();

        assert_eq!(hook.notify.summary, "Comodoro");
        assert_eq!(hook.notify.body, "Work started!");

        let toml = toml::to_string(&hook).unwrap();
        let back: Hook = toml::from_str(&toml).unwrap();
        assert_eq!(back.notify, hook.notify);
    }

    #[test]
    fn a_body_is_optional_and_never_written_empty() {
        let hook: Hook = toml::from_str(r#"notify = { summary = "Comodoro" }"#).unwrap();

        assert_eq!(hook.notify.summary, "Comodoro");
        assert!(hook.notify.body.is_empty());
        assert!(!toml::to_string(&hook).unwrap().contains("body"));
    }

    #[test]
    fn a_notification_with_nothing_to_show_is_refused() {
        for written in [
            r#"notify = { summary = "" }"#,
            r#"notify = { summary = "  " }"#,
            r#"notify = { body = "orphan" }"#,
            r#"notify = { summary = "s", tittle = "t" }"#,
        ] {
            assert!(toml::from_str::<Hook>(written).is_err(), "{written}");
        }
    }

    #[test]
    fn a_template_renders_values_and_defaults() {
        let hook: TemplateHook = toml::from_str(
            r#"notify = { summary = "New mail from $senderName", body = "${subject:-no subject} (${id})" }"#,
        )
        .unwrap();

        let lookup = |subject: &'static str| {
            move |name: &str| match name {
                "senderName" => Some(String::from("Alice")),
                "subject" => Some(String::from(subject)),
                "id" => Some(String::from("42")),
                _ => None,
            }
        };

        let notification = hook.notify.render(lookup("")).unwrap();
        assert_eq!(notification.summary, "New mail from Alice");
        assert_eq!(notification.body, "no subject (42)");

        let notification = hook.notify.render(lookup("Hi")).unwrap();
        assert_eq!(notification.body, "Hi (42)");
    }

    #[test]
    fn a_template_refuses_a_name_its_lookup_does_not_know() {
        let template = NotificationTemplate::new("$sendr", "").unwrap();

        assert_eq!(
            template.render(|_| None).unwrap_err(),
            NotificationTemplateError::UnknownVariable(String::from("sendr"))
        );
    }

    #[test]
    fn a_dollar_is_written_by_two_or_before_no_name() {
        let template = NotificationTemplate::new("Pay $$5, $5 or $", "$$id").unwrap();
        let notification = template.render(|_| None).unwrap();

        assert_eq!(notification.summary, "Pay $5, $5 or $");
        assert_eq!(notification.body, "$id");
    }

    #[test]
    fn a_malformed_variable_is_refused_when_read() {
        for (form, named) in [
            ("${subject:none}", "${subject:none}"),
            ("${subject-none}", "${subject-none}"),
            ("${}", "${}"),
            ("${1st}", "${1st}"),
            ("x ${id", "${id"),
        ] {
            let toml = format!("notify = {{ summary = \"s\", body = \"{form}\" }}");
            let err = toml::from_str::<TemplateHook>(&toml).unwrap_err();

            assert!(
                err.message().contains(&format!("`{named}`")),
                "{form}: {err}"
            );
        }
    }

    #[test]
    fn a_template_round_trips_and_refuses_a_blank_summary() {
        let hook: TemplateHook = toml::from_str(r#"notify = { summary = "${id:-none}" }"#).unwrap();
        let toml = toml::to_string(&hook).unwrap();
        let back: TemplateHook = toml::from_str(&toml).unwrap();

        assert_eq!(back.notify, hook.notify);
        assert!(!toml.contains("body"));
        assert!(toml::from_str::<TemplateHook>(r#"notify = { summary = " " }"#).is_err());
    }

    #[test]
    fn a_check_names_the_first_undeclared_variable() {
        let template = NotificationTemplate::new("$id in ${collection:-?}", "${mailbox}").unwrap();

        assert_eq!(
            template.check(|name| ["id", "collection"].contains(&name)),
            Err(NotificationTemplateError::UnknownVariable(String::from(
                "mailbox"
            )))
        );
        assert_eq!(
            template.check(|name| ["id", "collection", "mailbox"].contains(&name)),
            Ok(())
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_value_is_escaped_and_the_template_kept() {
        let template =
            NotificationTemplate::new("<b>$sender</b> & co", "${subject:-<i>none</i>}").unwrap();

        let lookup = |subject: &'static str| {
            move |name: &str| match name {
                "sender" => Some(String::from("Al & \"Bo\" <a@b.c> 'x'")),
                "subject" => Some(String::from(subject)),
                _ => None,
            }
        };

        let notification = template.render(lookup("")).unwrap();
        assert_eq!(
            notification.summary,
            "<b>Al &amp; &quot;Bo&quot; &lt;a@b.c&gt; &apos;x&apos;</b> & co"
        );
        assert_eq!(notification.body, "<i>none</i>");

        let link = "<a href=\"https://example.org\">Open invoice</a>";
        let notification = template.render(lookup(link)).unwrap();
        assert_eq!(
            notification.body,
            "&lt;a href=&quot;https://example.org&quot;&gt;Open invoice&lt;/a&gt;"
        );
    }

    #[test]
    fn a_value_loses_its_control_characters() {
        let template = NotificationTemplate::new("[$subject]\tx", "line\n$subject").unwrap();
        let subject = "a\nb\r\tc\u{1b}[31md\u{7f}e\u{202e}f\u{2066}g";
        let notification = template.render(|_| Some(String::from(subject))).unwrap();

        assert_eq!(notification.summary, "[a b  c[31mdefg]\tx");
        assert_eq!(notification.body, "line\na b  c[31mdefg");
    }
}
