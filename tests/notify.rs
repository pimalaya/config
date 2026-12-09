//! # Notify
//!
//! Notifications sent on a catalogue whose notify module is scripted: it
//! records each notification and answers as its view says.

use io_free::{
    notify::{NotifySendError, NotifySendParams},
    run::Run,
};
use pimalaya_config::notify::{Notification, NotificationTemplate};

/// The notify module: records each notification, answers from its view.
mod notify {
    use io_free::{
        app::{self, Serve},
        buffer::HostBuffers,
        notify::{NotifySend, NotifySendError, NotifySendParams},
        pump::Answer,
        slot,
        vocab::Yields,
    };

    /// Whether a notification service answers.
    pub struct Desktop(pub bool);

    impl AsRef<Desktop> for Desktop {
        fn as_ref(&self) -> &Desktop {
            self
        }
    }

    /// Records each notification sent.
    pub struct NotifyScripted<'a> {
        desktop: &'a Desktop,
        pub sent: Vec<NotifySendParams>,
    }

    impl<'a> app::Module<'a> for NotifyScripted<'a> {
        type Vocab = NotifySend;
        type View = &'a Desktop;

        fn new(desktop: &'a Desktop) -> Self {
            let sent = Vec::new();
            Self { desktop, sent }
        }
    }

    impl<V: Yields<NotifySend>> Serve<NotifySend, V> for NotifyScripted<'_> {
        fn serve<B: HostBuffers>(&mut self, params: NotifySendParams, answer: Answer<'_, V, B>) {
            let reply = match self.desktop.0 {
                true => Ok(()),
                false => Err(NotifySendError::Unavailable),
            };

            self.sent.push(params);
            answer.reply(V::reply(reply));
        }
    }

    pub type Module<'a> = NotifyScripted<'a>;
    pub type Slot = slot::Notify;
}

io_free::app! {
    notify: notify;
}

#[test]
fn a_rendered_template_is_sent_through_the_notify_module() {
    let desktop = notify::Desktop(true);
    let mut app = App::new(&desktop);

    let template = NotificationTemplate::new("New mail from $sender", "${subject:-none}").unwrap();
    let notification = template
        .render(|name| {
            (name == "sender")
                .then(|| String::from("Alice"))
                .or(Some(String::new()))
        })
        .unwrap();

    app.run(|io| notification.send(io)).unwrap();

    assert_eq!(
        app.modules.notify.sent,
        [NotifySendParams {
            summary: String::from("New mail from Alice"),
            body: String::from("none"),
            sound_name: None,
        }]
    );
}

#[test]
fn no_notification_service_is_the_hosts_answer() {
    let desktop = notify::Desktop(false);
    let mut app = App::new(&desktop);

    let notification = Notification {
        summary: String::from("Comodoro"),
        body: String::new(),
        sound_name: None,
    };

    let err = app.run(|io| notification.send(io)).unwrap_err();

    assert!(matches!(err, NotifySendError::Unavailable), "{err:?}");
    assert_eq!(app.modules.notify.sent.len(), 1);
}

/// The sound an alarm asks reaches the notify module with the rest.
#[test]
fn a_sound_name_is_sent_with_the_notification() {
    let desktop = notify::Desktop(true);
    let mut app = App::new(&desktop);

    let template = NotificationTemplate::new("Alarm", "$summary").unwrap();
    let mut notification = template
        .render(|name| (name == "summary").then(|| String::from("Standup")))
        .unwrap();

    assert_eq!(notification.sound_name, None);
    notification.sound_name = Some(String::from("alarm-clock-elapsed"));

    app.run(|io| notification.send(io)).unwrap();

    assert_eq!(
        app.modules.notify.sent,
        [NotifySendParams {
            summary: String::from("Alarm"),
            body: String::from("Standup"),
            sound_name: Some(String::from("alarm-clock-elapsed")),
        }]
    );
}
