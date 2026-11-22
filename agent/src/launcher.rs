//! The "Screen Time" icon in the app grid. Clicking it runs `ost app`, which
//! opens the person's own page in the browser (time left, ask for more) or,
//! for a parent, the console.
//! Wraps one desktop entry and one icon under /usr/local/share, next to
//! /usr/local/bin/ost. Both are recorded in `created`, so `ost recover`
//! removes them; it never touches /usr/share or anyone's own launchers.

use crate::system::{make_parents, System};

pub const DESKTOP: &str = "/usr/local/share/applications/openscreentime.desktop";
pub const ICON: &str = "/usr/local/share/icons/hicolor/scalable/apps/openscreentime.svg";

/// The brand mark (web/public/favicon.svg), light colours only: icon
/// renderers ignore the favicon's dark-mode media query.
const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <path d="M17.92 0H46.08C55.936 0 64 8.064 64 17.92V46.08C64 55.936 55.936 64 46.08 64H17.92C8.064 64 0 55.936 0 46.08V17.92C0 8.064 8.064 0 17.92 0Z" fill="#f4f2ee" stroke="#e0dcd4" stroke-width="1"/>
  <circle cx="32" cy="32" r="21" fill="none" stroke="#cfcac0" stroke-width="9"/>
  <path d="M32 11A21 21 0 0 1 44.34 48.99" fill="none" stroke="#2e7d46" stroke-width="9"/>
  <circle cx="44.34" cy="48.99" r="4.5" fill="#2e7d46"/>
  <path d="M32 3.5v15" fill="none" stroke="#1e1c19" stroke-width="4" stroke-linecap="round"/>
</svg>
"##;

fn desktop_entry(exe: &str) -> String {
    // Icon is a full path: /usr/local/share/icons has no theme cache.
    format!(
        "[Desktop Entry]\nType=Application\nName=Screen Time\n\
         Comment=See how much time is left and ask for more\n\
         Exec={exe} app\nIcon={ICON}\nTerminal=false\nCategories=Utility;\n\
         Keywords=OpenScreenTime;time;limit;ask;\n"
    )
}

/// Write both files if they're missing or out of date (a new `ost`, a moved
/// binary). Errors are reported, never fatal: no icon is no lockout.
pub fn install(sys: &dyn System, exe: &str, created: &mut Vec<String>) {
    for (path, content) in [(ICON, ICON_SVG.to_string()), (DESKTOP, desktop_entry(exe))] {
        if sys.read(path).as_deref() == Some(content.as_str()) {
            continue;
        }
        make_parents(sys, path, created);
        match sys.write(path, &content, 0o644, 0) {
            Ok(()) if !created.iter().any(|c| c == path) => created.push(path.into()),
            Ok(()) => {}
            Err(e) => eprintln!("launcher: {e}"),
        }
    }
}
