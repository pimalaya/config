---
cairn: spec
capability: notify
status: current
---

# Notifications

The `notify` module reads desktop notifications from a configuration: `Notification`, ready to send through io-notify's `NotifySend`, and `NotificationTemplate`, whose variables the caller fills when it sends it.

### Requirement: A notification template reads as a notification does
`notify::NotificationTemplate` SHALL deserialize from the table `notify::Notification` reads, `{ summary, body }`, the summary required and not blank, the body defaulting to empty, unknown keys refused, and SHALL serialize back to it, omitting an empty body. A malformed variable SHALL be refused when the template is read.

#### Scenario: A blank summary
- **GIVEN** `notify = { summary = " ", body = "x" }`
- **WHEN** it is read as a template
- **THEN** reading fails, saying the summary is empty

### Requirement: A template renders with the shell's syntax
`render` SHALL expand `$name` and `${name}` to the value the caller's lookup answers, `${name:-default}` to the default when that value is empty, and `$$` to a `$`, in both the summary and the body, and SHALL answer the ready notification. A name starts with an ASCII letter or `_` and goes on with ASCII letters, digits and `_`; a `$` followed by neither `$`, `{` nor a name SHALL stay as it is, and a default SHALL be taken as written, never expanded. A name the lookup does not know SHALL fail the render, naming it. Any other `${...}` form, `${name:default}` and an unclosed `${` among them, SHALL be refused naming it, so a template written for another syntax is never half expanded. Nothing else SHALL be expanded: no tilde, no path, no command.

#### Scenario: A value and a default
- **GIVEN** the template `summary = "New mail from $senderName"`, `body = "${subject:-no subject}"`
- **WHEN** it renders with `senderName` = `Alice` and `subject` empty
- **THEN** the notification reads "New mail from Alice", "no subject"

#### Scenario: An unknown name
- **GIVEN** the template `summary = "$sendr"`
- **WHEN** it renders with a lookup knowing `senderName` alone
- **THEN** rendering fails, naming `sendr`

#### Scenario: A literal dollar
- **GIVEN** the template `summary = "Pay $$5, $5 or $"`
- **WHEN** it renders
- **THEN** the notification reads "Pay $5, $5 or $"

#### Scenario: Another syntax
- **GIVEN** `notify = { summary = "s", body = "${subject:none}" }`
- **WHEN** it is read as a template
- **THEN** reading fails, naming `${subject:none}`

### Requirement: A template is checked against the names a caller declares
`check` SHALL fail, naming the first variable the caller does not declare, and SHALL succeed otherwise, a `${name:-default}` included, without any value being asked for.

#### Scenario: A configuration read
- **GIVEN** a caller declaring `id` and `collection`
- **WHEN** it checks `summary = "$id in ${collection:-?}"`, `body = "${mailbox}"`
- **THEN** the check fails naming `mailbox`

### Requirement: A value is text, never markup
`render` SHALL write a value its lookup answers as text: a line break (`\n`, `\r`) or a tab as a space, every other control character and every bidirectional embedding, override and isolate (U+202A to U+202E, U+2066 to U+2069) dropped, and, on the platforms whose daemon reads the XDG notification markup (Unix but macOS), `&`, `<`, `>`, `"` and `'` written as `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&apos;`, in the summary as in the body, a daemon's format being free to read markup in either. The template's own text and a `${name:-default}` default SHALL be written as they are, so a template may hold markup of its own.

#### Scenario: A subject holding a link
- **GIVEN** the template `body = "<b>$subject</b>"`
- **WHEN** it renders on Linux with `subject` = `<a href="https://example.org">Open invoice</a>`
- **THEN** the body reads `<b>&lt;a href=&quot;https://example.org&quot;&gt;Open invoice&lt;/a&gt;</b>`, which a daemon shows as bold text, never as a link

#### Scenario: A subject holding a line break
- **GIVEN** the template `summary = "[$subject]"`
- **WHEN** it renders with `subject` = `a`, a line break, then `b`
- **THEN** the summary reads `[a b]`

### Requirement: A notification is sent through the notify module
`Notification::send` SHALL yield one `NotifySend` holding the summary and the body, and SHALL answer the host's reply: `NotifySendError::Unavailable` when no notification service answers, the application going on.

#### Scenario: No desktop
- **GIVEN** an application whose notify module finds no notification service
- **WHEN** a notification is sent
- **THEN** the send answers `Unavailable`, and nothing else fails

### Requirement: A notification asks its sound
`notify::Notification` SHALL carry `sound_name`, a name of the freedesktop sound naming specification such as `alarm-clock-elapsed`, `None` when read from a table or rendered from a template, set by the caller (an `AUDIO` alarm), and `Notification::send` SHALL pass it in `NotifySendParams` with the summary and the body. A table SHALL NOT read a sound: its keys stay `summary` and `body`.

#### Scenario: An alarm asking its sound
- **GIVEN** a rendered notification whose `sound_name` the caller set to `alarm-clock-elapsed`
- **WHEN** it is sent
- **THEN** the notify module gets the summary, the body and that sound name
