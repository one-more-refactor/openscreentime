//! Tell a person something on their own screen.
//! Wraps `runuser -u USER -- gdbus call … org.freedesktop.Notifications.Notify`
//! on that user's session bus (`/run/user/<uid>/bus`). gdbus ships with every
//! GNOME (libglib2.0-bin); notify-send (libnotify-bin) often doesn't.
//! It never runs anything in the user's session but that one call, never
//! goes through a shell, and a failure (nobody logged in) is silently fine.

use crate::account::Login;
use crate::launcher;
use crate::system::System;

const NOTIFY: &str = "gdbus call --session --dest org.freedesktop.Notifications \
    --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify 'OpenScreenTime' 0";

/// `urgent`: critical, so GNOME keeps it on screen until it is clicked
/// away (the warnings, time's up); otherwise a toast that goes to the tray.
pub fn send(sys: &dyn System, to: &Login, title: &str, body: &str, urgent: bool) {
    let bus = format!(
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{}/bus",
        to.uid
    );
    // desktop-entry: GNOME shows the "Screen Time" name and icon (launcher.rs).
    let hints = format!(
        "{{\"urgency\": <byte {}>, \"desktop-entry\": <'openscreentime'>}}",
        if urgent { 2 } else { 1 }
    );
    let (title, body) = (literal(title), literal(body));
    let mut args = vec!["-u", &to.name, "--", "env", &bus];
    args.extend(NOTIFY.split_whitespace());
    let icon = literal(launcher::ICON);
    args.extend([
        icon.as_str(),
        title.as_str(),
        body.as_str(),
        "[]",
        hints.as_str(),
        "10000",
    ]);
    let _ = sys.run("runuser", &args);
}

/// gdbus reads each argument as GVariant text: make it a string literal.
fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}
