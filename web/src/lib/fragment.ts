// Secrets arrive in the URL fragment, which the browser never sends to a
// server, so they can't land in an access log:
//
//   /#setup=…   the first-run link the server logs at start
//   /kid#t=…    the kid token `ost app` opens the kid page with
//
// Each is read once and removed from the address bar (replaceState, so there
// is no history entry to go Back to). The setup token is taken at the very
// first render, before a redirect to /login can throw the fragment away.

const TOKEN = "[A-Za-z0-9_-]+";

export function readFragmentParam(hash: string, name: string): string | null {
  const m = new RegExp(`[#&]${name}=(${TOKEN})`).exec(hash);
  return m ? m[1] : null;
}

export function stripFragmentParam(hash: string, name: string): string {
  const rest = hash.replace(new RegExp(`[#&]${name}=${TOKEN}`), "");
  if (rest === "" || rest === "#") return "";
  return rest.startsWith("&") ? `#${rest.slice(1)}` : rest;
}

/** Read a token from the address bar and remove it there. */
export function takeFromFragment(name: string): string | null {
  const { hash, pathname, search } = window.location;
  const token = readFragmentParam(hash, name);
  if (token === null) return null;
  window.history.replaceState(window.history.state, "", pathname + search + stripFragmentParam(hash, name));
  return token;
}

const SETUP_KEY = "ost-setup";

/** The first-run setup code: from the link (kept for this tab, so a reload
 * mid-setup doesn't lose it), or "" when there is none. */
export function setupToken(): string {
  const fromLink = takeFromFragment("setup");
  try {
    if (fromLink) sessionStorage.setItem(SETUP_KEY, fromLink);
    return fromLink ?? sessionStorage.getItem(SETUP_KEY) ?? "";
  } catch {
    return fromLink ?? "";
  }
}

export function forgetSetupToken(): void {
  try {
    sessionStorage.removeItem(SETUP_KEY);
  } catch {
    /* nothing kept */
  }
}
