//! The key to a kid's own page. Each managed person's `kid_token` from the
//! server goes to `/run/openscreentime/kid/<uid>` (mode 0400, owned by that
//! user), so `ost app` run by the kid can open their page — and nobody
//! else's. Wraps plain files in /run (gone at reboot, rewritten by the loop).
//! It never writes a token for an unmanaged login, and removes stale ones.

use crate::account::Login;
use crate::sync::Person;
use crate::system::System;

pub const DIR: &str = "/run/openscreentime/kid";

pub fn reconcile(sys: &dyn System, people: &[(Login, Person)]) {
    let mut keep = vec![];
    for (login, person) in people {
        let Some(token) = &person.kid_token else {
            continue;
        };
        let path = format!("{DIR}/{}", login.uid);
        keep.push(login.uid.to_string());
        if sys.read(&path).as_deref() != Some(token.as_str()) {
            if let Err(e) = sys.write(&path, token, 0o400, login.uid) {
                eprintln!("{e}");
            }
        }
    }
    for name in sys.list(DIR) {
        if !keep.contains(&name) {
            let _ = sys.remove(&format!("{DIR}/{name}"));
        }
    }
}
