//! The "this site is blocked" page. A blocked site's name points at this
//! computer (`hosts.rs`), so a browser that asks for it over plain HTTP gets
//! a page that says why, instead of an error.
//! Wraps two sockets, `127.0.0.1:80` and `[::1]:80` — loopback only, so
//! nothing off this computer can ever reach them. It answers every request
//! with the same small page and reads nothing but the request's `Host`
//! line; it never serves a file, never keeps a connection, and gives up
//! quietly if something else already has port 80.
//! HTTPS can't be answered (that would take a certificate for someone
//! else's site): there the browser shows its own "can't connect" page.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

pub const ADDRS: [&str; 2] = ["127.0.0.1:80", "[::1]:80"];

/// Start answering, one thread per socket. Called once by `ost run`, when
/// the first site is blocked.
pub fn start() {
    for addr in ADDRS {
        match TcpListener::bind(addr) {
            Ok(l) => drop(std::thread::spawn(move || serve(l))),
            Err(e) => eprintln!("block page: {addr} is taken ({e}); blocked sites show an error"),
        }
    }
}

/// Answer one request after the other, for as long as the service runs.
pub fn serve(listener: TcpListener) {
    for conn in listener.incoming().flatten() {
        let _ = answer(conn);
    }
}

fn answer(mut conn: TcpStream) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(2)))?;
    conn.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut buf = [0u8; 2048];
    let n = conn.read(&mut buf)?;
    let body = page(&host(&String::from_utf8_lossy(&buf[..n])));
    // 403, uncached: when the block ends, the real site is back at once.
    write!(
        conn,
        "HTTP/1.1 403 Forbidden\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The site the browser asked for — only if it is a plain domain, so
/// nothing from the request is ever echoed into the page as markup.
pub fn host(request: &str) -> String {
    let line = request
        .lines()
        .find_map(|l| l.strip_prefix("Host:").or_else(|| l.strip_prefix("host:")));
    let name = line.unwrap_or("").trim().split(':').next().unwrap_or("");
    let name = name.strip_prefix("www.").unwrap_or(name).to_lowercase();
    if ost_rules::is_domain(&name) {
        name
    } else {
        String::new()
    }
}

pub fn page(site: &str) -> String {
    let what = if site.is_empty() { "This site" } else { site };
    PAGE.replace("{site}", what)
}

/// The brand's mark, paper, ink and green (brand/board.html), light and dark.
const PAGE: &str = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Blocked · Screen Time</title>
<style>
:root{--paper:#f4f2ee;--card:#fff;--line:#e6e3dd;--ink:#1e1c19;--soft:#57544e;--track:#d5d1c9;--green:#2e7d46}
@media (prefers-color-scheme:dark){:root{--paper:#171614;--card:#201e1b;--line:#302c27;--ink:#f3f0ea;--soft:#b4aea4;--track:#423d37;--green:#46b06a}}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:grid;place-items:center;padding:24px;background:var(--paper);color:var(--ink);
font:16px/1.5 system-ui,-apple-system,"Segoe UI",Cantarell,Roboto,sans-serif}
main{width:100%;max-width:440px;padding:40px 32px 32px;text-align:center;background:var(--card);border:1px solid var(--line);border-radius:24px}
svg{display:block;margin:0 auto 24px}
main{animation:in .64s cubic-bezier(.2,.7,.2,1) both}
@keyframes in{from{opacity:0;transform:translateY(8px)}}
@media (prefers-reduced-motion:reduce){main{animation:none}}
h1{margin:0 0 8px;font-size:1.5rem;line-height:1.25;font-weight:650;letter-spacing:-.01em;overflow-wrap:anywhere}
p{margin:0;color:var(--soft)}
.how{margin-top:24px;padding-top:20px;border-top:1px solid var(--line);font-size:.875rem}
b{color:var(--ink);font-weight:600}
</style></head><body><main>
<svg width="72" height="72" viewBox="0 0 64 64" role="img" aria-label="Screen Time">
<circle cx="32" cy="32" r="21" fill="none" stroke="var(--track)" stroke-width="9"/>
<path d="M32 11A21 21 0 0 1 44.34 48.99" fill="none" stroke="var(--green)" stroke-width="9"/>
<circle cx="44.34" cy="48.99" r="4.5" fill="var(--green)"/>
<path d="M32 3.5v15" fill="none" stroke="var(--ink)" stroke-width="4" stroke-linecap="round"/>
</svg>
<h1>{site} is blocked</h1>
<p>Your family has switched this site off on this computer.</p>
<p class="how">Think it should be open? Ask a parent, or open <b>Screen Time</b> from your apps to see what's blocked.</p>
</main></body></html>
"##;
