// THE KID'S PAGE — opened by `ost app` with the kid token in the fragment
// (`/kid#t=…`). The ring filling up, time left in friendly words, what's
// blocked, and "Ask for more time" with a QR code for a parent's phone.
// Calls: GET /api/kid, POST /api/kid/ask (Bearer kid token; no parent chrome).
import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "../api";
import type { KidDay } from "../types";
import { takeFromFragment } from "../lib/fragment";
import { whenLabel } from "../lib/day";
import { Ring, RingNumber } from "../components/Ring";
import { Avatar } from "../components/AvatarRing";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { Mark } from "../components/Wordmark";
import { QrCode } from "../components/QrCode";
import { TextInput } from "../components/TextInput";

const KEY = "ost-kid-token";

/** The token: from the link (then out of the address bar), or kept for this tab. */
function kidToken(): string {
  const t = takeFromFragment("t");
  try {
    if (t) sessionStorage.setItem(KEY, t);
    return t ?? sessionStorage.getItem(KEY) ?? "";
  } catch {
    return t ?? "";
  }
}

/** "1 hour and 20 minutes", "45 minutes", "1 minute". */
export function friendly(mins: number): string {
  const m = Math.max(0, Math.round(mins));
  const h = Math.floor(m / 60);
  const r = m % 60;
  const part = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
  if (h === 0) return part(r, "minute");
  return r ? `${part(h, "hour")} and ${part(r, "minute")}` : part(h, "hour");
}

/** The one sentence the page is for. */
export function kidSentence(k: KidDay, now = new Date()): string {
  const at = (iso: string | null) => (iso ? whenLabel(iso, now) : "");
  if (k.paused) return "Screens are paused for now.";
  if (!k.allowed) {
    if (k.reason === "bedtime") return k.resume_at ? `It's bedtime. Sleep well — see you at ${at(k.resume_at)}!` : "It's bedtime. Sleep well!";
    if (k.reason === "outside_hours") return k.resume_at ? `Not screen time right now. Back ${/^\d/.test(at(k.resume_at)) ? "at " : ""}${at(k.resume_at)}.` : "Not screen time right now.";
    return "That's all for today. See you tomorrow!";
  }
  // stop_at carries the computer's offset; override_until is UTC.
  if (k.override_until) return `Free time until ${at(k.stop_at ?? k.override_until)}!`;
  if (k.minutes_left === null) return "No limit today. Enjoy!";
  if (k.minutes_left <= 15) return `Almost done — ${friendly(k.minutes_left)} left.`;
  return `You have ${friendly(k.minutes_left)} left.`;
}

/** Finished the day under the limit: bedtime came first, with time to spare. */
const underLimit = (k: KidDay) => !k.allowed && k.reason === "bedtime" && k.limit_minutes !== null && (k.budget_left_minutes ?? 0) > 0;

function Burst() {
  return (
    <span className="kid-burst" aria-hidden="true">
      {Array.from({ length: 12 }, (_, i) => (
        <i key={i} style={{ transform: `rotate(${i * 30}deg)` }} />
      ))}
    </span>
  );
}

function AskForMore({ token, day, onAsked }: { token: string; day: KidDay; onAsked: () => void }) {
  const [open, setOpen] = useState(false);
  const [minutes, setMinutes] = useState(30);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const waiting = day.pending_ask;

  async function ask() {
    setBusy(true);
    setError(null);
    try {
      await api.kidAsk(token, minutes, note.trim());
      // Closed for good: once answered, the page is back to the plain view.
      setOpen(false);
      setNote("");
      onAsked();
    } catch {
      setError("Couldn't send it — try again in a moment.");
    } finally {
      setBusy(false);
    }
  }

  if (waiting) {
    return (
      <section className="kid-card kid-asked" aria-live="polite">
        <h2 className="kid-h">You asked for {friendly(waiting.minutes)} more</h2>
        <p className="kid-p">Show this to a grown-up. They scan it with their phone and say yes or no.</p>
        <QrCode value={waiting.approve_url} size={196} label="A code for a grown-up's phone" />
        <p className="kid-wait">
          <span className="kid-dots" aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
          Waiting for an answer…
        </p>
      </section>
    );
  }

  if (!open) {
    return (
      <Button size="lg" icon="ask" className="kid-ask-btn" onClick={() => setOpen(true)}>
        Ask for more time
      </Button>
    );
  }

  return (
    <form
      className="kid-card"
      onSubmit={(e) => {
        e.preventDefault();
        void ask();
      }}
    >
      <h2 className="kid-h">How much more?</h2>
      <div className="pills kid-minutes" role="radiogroup" aria-label="How much more">
        {[15, 30, 60].map((m) => (
          <button key={m} type="button" role="radio" aria-checked={minutes === m} className="pill" data-on={minutes === m} onClick={() => setMinutes(m)}>
            {friendly(m)}
          </button>
        ))}
      </div>
      <TextInput label="Why? (if you like)" value={note} maxLength={200} onChange={(e) => setNote(e.target.value)} placeholder="e.g. finishing my homework" />
      <div className="kid-row">
        <Button type="submit" disabled={busy}>
          {busy ? "Sending…" : "Ask"}
        </Button>
        <Button variant="quiet" onClick={() => setOpen(false)}>
          Never mind
        </Button>
      </div>
      {error && (
        <p className="hint" data-error="true" role="alert">
          {error}
        </p>
      )}
    </form>
  );
}

export function Kid() {
  const [token] = useState(kidToken);
  const [day, setDay] = useState<KidDay | null>(null);
  const [offline, setOffline] = useState(false);
  const [expired, setExpired] = useState(false);
  const [cheer, setCheer] = useState<string | null>(null);
  const askedId = useRef<string | null>(null);

  const load = useCallback(async () => {
    if (!token) return;
    try {
      const k = await api.getKid(token);
      setDay(k);
      setOffline(false);
      if (k.pending_ask) askedId.current = k.pending_ask.id;
      // The ask we were waiting on got its answer.
      if (askedId.current && k.last_answer?.id === askedId.current && !k.pending_ask) {
        askedId.current = null;
        setCheer(k.last_answer.status === "approved" ? `Yes! ${friendly(k.last_answer.minutes)} more.` : "Not this time — maybe later.");
      }
    } catch (e) {
      if (e instanceof api.ApiError && e.status === 401) setExpired(true);
      else setOffline(true);
    }
  }, [token]);

  useEffect(() => {
    void load();
    const t = setInterval(() => void load(), day?.pending_ask ? 4000 : 15000);
    return () => clearInterval(t);
  }, [load, day?.pending_ask]);

  // A day finished under the limit is worth one small cheer (once a day).
  useEffect(() => {
    if (!day || !underLimit(day)) return;
    const key = `ost-kid-cheered-${new Date().toDateString()}`;
    try {
      if (localStorage.getItem(key)) return;
      localStorage.setItem(key, "1");
    } catch {
      /* cheer anyway */
    }
    setCheer("You finished today under your limit. Nice one!");
  }, [day]);

  if (!token || expired) {
    return (
      <div className="kid">
        <Mark size={40} />
        <p className="kid-say">{expired ? "This page has expired." : "This page needs its link."}</p>
        <p className="kid-p">Open OpenScreenTime from the menu on your computer again (or run ost app).</p>
      </div>
    );
  }

  // The ring is the hero: big on a laptop, still inside a phone's width.
  const size = Math.max(200, Math.min(320, window.innerWidth - 48));
  // The number is minutes until the screen stops; the ring is today's budget.
  const left = day?.minutes_left ?? null;
  const used = day?.used_minutes ?? 0;
  const budget = day?.budget_left_minutes ?? null;
  const frac = !day || day.override_until || day.limit_minutes === null || budget === null ? null : used + budget > 0 ? used / (used + budget) : 1;
  const blocked = day ? [...day.blocked.categories, ...day.blocked.apps, ...day.blocked.sites] : [];

  return (
    <div className="kid" data-cheer={!!cheer}>
      {offline && (
        <p className="banner banner-warn kid-offline" role="status">
          <Icon name="offline" size={18} />
          <span className="banner-main">Can't reach home — your time is still counted on this computer.</span>
        </p>
      )}
      {!day ? (
        <p className="kid-say">{offline ? "" : "One moment…"}</p>
      ) : (
        <>
          <header className="kid-hi">
            <Avatar name={day.name} seed={day.name} avatar={day.avatar} size={40} />
            <span>Hi {day.name}</span>
          </header>
          <div className="kid-ring">
            {cheer && <Burst />}
            <Ring
              size={size}
              used={frac}
              minutesLeft={day.allowed ? left : 0}
              paused={day.paused}
              label={kidSentence(day)}
            >
              {day.allowed && left !== null ? (
                <RingNumber size={size} value={String(left >= 60 ? `${Math.floor(left / 60)} h ${String(left % 60).padStart(2, "0")}` : left)} unit={left >= 60 ? "left" : "min left"} />
              ) : (
                <Icon name={day.paused ? "pause" : day.reason === "bedtime" ? "moon" : day.allowed ? "sun" : "clock"} size={Math.round(size * 0.19)} />
              )}
            </Ring>
          </div>
          <p className="kid-say">{kidSentence(day)}</p>
          {cheer && (
            <p className="kid-cheer" role="status">
              {cheer}
            </p>
          )}

          <AskForMore token={token} day={day} onAsked={() => void load()} />
          <p className="kid-seen">Your parents can see how long you're on, which apps were open and the names of the sites you visit — not the pages, your searches or your messages.</p>

          {(blocked.length > 0 || day.app_limits.length > 0) && (
            <section className="kid-card">
              <h2 className="kid-h">Not on this computer</h2>
              {blocked.length > 0 && (
                <ul className="kid-chips">
                  {blocked.map((b) => (
                    <li key={b} className="chip">
                      <Icon name="block" size={14} />
                      {b}
                    </li>
                  ))}
                </ul>
              )}
              {day.app_limits.map((a) => (
                <p key={a.app} className="kid-p">
                  {a.name}: {friendly(a.minutes)} a day
                </p>
              ))}
            </section>
          )}
        </>
      )}
      <Mark size={22} className="kid-mark" />
    </div>
  );
}
