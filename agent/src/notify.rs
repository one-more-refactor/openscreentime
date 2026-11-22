//! Tell a person something on their own screen.
//! Wraps `runuser -u USER -- gdbus call … org.freedesktop.Notifications.Notify`
//! on that user's session bus (`/run/user/<uid>/bus`). gdbus ships with every
//! GNOME (libglib2.0-bin); notify-send (libnotify-bin) often doesn't.
//! It never runs anything in the user's session but that one call, never
//! goes through a shell, and a failure (nobody logged in) is silently fine.

use crate::account::Login;
use crate::system::System;

const NOTIFY: &str = "gdbus call --session --dest org.freedesktop.Notifications \
    --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify 'OpenScreenTime' 0 ''";

/// `urgent`: shown as critical (the last minute, time's up).
pub fn send(sys: &dyn System, to: &Login, title: &str, body: &str, urgent: bool) {
    let bus = format!(
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{}/bus",
        to.uid
    );
    let hints = format!("{{\"urgency\": <byte {}>}}", if urgent { 2 } else { 1 });
    let (title, body) = (literal(title), literal(body));
    let mut args = vec!["-u", &to.name, "--", "env", &bus];
    args.extend(NOTIFY.split_whitespace());
    args.extend([title.as_str(), body.as_str(), "[]", hints.as_str(), "10000"]);
    let _ = sys.run("runuser", &args);
}

/// gdbus reads each argument as GVariant text: make it a string literal.
fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}
