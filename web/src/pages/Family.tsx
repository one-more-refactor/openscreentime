// FAMILY — the home screen: a greeting and one verdict sentence, Pause
// everything, then one card per person (ring, time left, asks answered right
// on the card). Adding a person is a small sheet here.
// Calls: GET /api/family (via lib/family), POST /api/members, /api/members/{id}/pause, /api/asks/{id}/approve|deny.
import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import * as api from "../api";
import type { Ask, Device, FamilyChild, StopReason } from "../types";
import { useToast, errMsg } from "../lib/toast";
import { useFamily, familyChanged, minutesLeft, ringTarget, stoppedBy } from "../lib/family";
import { unlockedUntil, whenLabel } from "../lib/day";
import { useCountUp } from "../lib/useCountUp";
import { FACES } from "../lib/avatar";
import { ago, duration } from "../lib/format";
import { AvatarRing } from "../components/AvatarRing";
import { Button, buttonClass } from "../components/Button";
import { Icon } from "../components/Icon";
import { Mark } from "../components/Wordmark";
import { Modal } from "../components/Modal";
import { TextInput } from "../components/TextInput";
import { PauseEverything } from "../components/PauseEverything";
import { PageHead } from "../layout/PageHead";

/** The card's headline for a stop, on the computer's clock. */
export function stopHeadline(c: FamilyChild, now = new Date()): string | null {
  const until = c.rules?.resume_at ? whenLabel(c.rules.resume_at, now) : "";
  switch (stoppedBy(c)) {
    case "limit":
      return "Time's up for today";
    case "bedtime":
      return until ? `Bedtime until ${until}` : "Bedtime";
    case "outside_hours":
      return until ? `Outside allowed hours until ${until}` : "Outside allowed hours";
    case "paused":
      return "Paused";
    default:
      return null;
  }
}

const STOP_TAG: Record<StopReason, string> = {
  limit: "Time's up",
  bedtime: "Bedtime",
  outside_hours: "Outside hours",
  paused: "Paused",
};

function TimeLine({ child }: { child: FamilyChild }) {
  const left = minutesLeft(child);
  const shown = useCountUp(left ?? child.used_minutes);
  if (child.paused) return <p className="pc-time">Paused by you</p>;
  const stop = stopHeadline(child);
  if (stop) {
    return (
      <p className="pc-time" data-tone="stop">
        <b>{stop}</b> · {duration(child.used_minutes)} used
      </p>
    );
  }
  if (left === null) {
    return (
      <p className="pc-time">
        <b className="num">{duration(shown)}</b> today · no limit set
      </p>
    );
  }
  const unlocked = unlockedUntil(child.rules);
  return (
    <p className="pc-time" data-tone={left <= 15 ? "warn" : undefined}>
      <b className="num">{duration(shown)}</b> left
      {unlocked ? ` · until ${unlocked}` : ` of ${duration(child.limit_minutes ?? 0)}`}
      {child.earned_minutes > 0 && <span className="pc-earned"> · {child.earned_minutes} min more given</span>}
    </p>
  );
}

/** An ask for time, answered right on the card. */
export function AskRow({ ask, name, className = "pc-req" }: { ask: Ask; name: string; className?: string }) {
  const { toast } = useToast();
  const [busy, setBusy] = useState(false);
  async function answer(yes: boolean) {
    setBusy(true);
    try {
      await api.answerAsk(ask.id, yes);
      toast(yes ? `Gave ${name} ${ask.minutes} more minutes.` : `Told ${name} not now.`);
      familyChanged();
    } catch (e) {
      toast(errMsg(e, "That didn't go through. Try again."), "crit");
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className={className} role="group" aria-label="A request for time">
      <Icon name="ask" size={18} className={`${className}-ic`} />
      <div className={`${className}-text`}>
        <span>
          Asked for {ask.minutes} more minutes · <span className="num">{ago(ask.created_at)}</span>
        </span>
        {ask.note && <span className={`${className}-reason`}>“{ask.note}”</span>}
      </div>
      <div className={`${className}-actions`}>
        <Button size="sm" disabled={busy} onClick={() => void answer(true)}>
          Give {ask.minutes} min
        </Button>
        <Button size="sm" variant="quiet" disabled={busy} onClick={() => void answer(false)}>
          Not now
        </Button>
      </div>
    </div>
  );
}

function PersonCard({ child, asks }: { child: FamilyChild; asks: Ask[] }) {
  const { toast } = useToast();
  const left = minutesLeft(child);
  const stop = stoppedBy(child);
  const where = child.devices.length === 0 ? "No computer yet" : child.devices.length === 1 ? child.devices[0].name : `${child.devices.length} computers`;
  return (
    <li className="pc card" data-paused={child.paused}>
      <div className="pc-hd">
        <AvatarRing
          name={child.name}
          seed={child.key}
          avatar={child.avatar}
          used={child.used_minutes}
          target={ringTarget(child.used_minutes, left)}
          left={left}
          paused={child.paused}
        />
        <div className="pc-who">
          <Link to={`/child/${encodeURIComponent(child.key)}`} className="pc-name">
            {child.name}
          </Link>
          <p className="pc-meta">{where}</p>
        </div>
        {stop && <span className={`tag${stop === "paused" ? "" : " tag-stop"}`}>{STOP_TAG[stop]}</span>}
      </div>
      <TimeLine child={child} />
      {asks.map((a) => (
        <AskRow key={a.id} ask={a} name={child.name} />
      ))}
      {child.paused && (
        <div className="pc-req">
          <Icon name="pause" size={18} className="pc-req-ic pc-req-ic-quiet" />
          <div className="pc-req-text">Time keeps for when you resume.</div>
          <div className="pc-req-actions">
            <Button
              size="sm"
              variant="secondary"
              icon="play"
              onClick={() =>
                void api
                  .pause(child.id, false)
                  .then(() => (toast(`${child.name} is back on.`), familyChanged()))
                  .catch((e) => toast(errMsg(e, "Couldn't resume."), "crit"))
              }
            >
              Resume
            </Button>
          </div>
        </div>
      )}
    </li>
  );
}

/** Add a person: a name and, if you like, a face. Their rules come after. */
export function AddPerson({ open, onClose }: { open: boolean; onClose: () => void }) {
  const navigate = useNavigate();
  const [name, setName] = useState("");
  const [face, setFace] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function add() {
    if (!name.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const m = await api.createMember(name.trim(), face || undefined);
      familyChanged();
      onClose();
      setName("");
      setFace("");
      navigate(`/child/${encodeURIComponent(m.id)}/rules`);
    } catch (e) {
      setError(errMsg(e, "Couldn't add them."));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Add a person"
      footer={
        <>
          <Button variant="quiet" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={busy || !name.trim()} onClick={() => void add()}>
            Add
          </Button>
        </>
      }
    >
      <div className="stack">
        <TextInput label="Name" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} autoComplete="off" error={error} />
        <FacePicker name={name} face={face} onPick={setFace} />
        <p className="hint">They start with no limits. You set their rules next; their login is linked when you set up a computer.</p>
      </div>
    </Modal>
  );
}

export function FacePicker({ name, face, onPick }: { name: string; face: string; onPick: (f: string) => void }) {
  return (
    <fieldset className="pp-sheet-group">
      <legend className="label">Face</legend>
      <div className="pills" role="radiogroup" aria-label="Their face">
        <button type="button" role="radio" aria-checked={face === ""} className="pill pill-face" data-on={face === ""} onClick={() => onPick("")}>
          {(name.trim() || "?").slice(0, 1).toUpperCase()}
        </button>
        {FACES.map((f) => (
          <button key={f} type="button" role="radio" aria-checked={face === f} className="pill pill-face" data-on={face === f} aria-label={`Use ${f} as their face`} onClick={() => onPick(f)}>
            {f}
          </button>
        ))}
      </div>
    </fieldset>
  );
}

/** The three-second answer to "is everyone OK?". */
export function familyVerdict(children: FamilyChild[]): string {
  if (children.length === 0) return "Nobody to look after yet.";
  const by = (kind: StopReason) => children.filter((c) => stoppedBy(c) === kind);
  const say = (list: FamilyChild[], one: (n: string) => string, many: (n: number) => string) =>
    list.length ? [list.length === 1 ? one(list[0].name) : many(list.length)] : [];
  const parts = [
    ...say(by("paused"), (n) => `${n} is paused.`, (n) => `${n} people are paused.`),
    ...say(by("limit"), (n) => `${n} is out of time.`, (n) => `${n} people are out of time.`),
    ...say(by("bedtime"), (n) => `It's bedtime for ${n}.`, (n) => `It's bedtime for ${n} people.`),
    ...say(by("outside_hours"), (n) => `${n} is outside their allowed hours.`, (n) => `${n} people are outside their allowed hours.`),
  ];
  if (parts.length === 0) parts.push("Everyone is within their time.");
  parts.push(...say(children.filter((c) => c.pending_requests > 0), (n) => `${n} asked for more.`, (n) => `${n} people asked for more.`));
  return parts.join(" ");
}

function Offline({ devices }: { devices: Device[] }) {
  const dark = devices.filter((d) => d.status === "offline");
  if (dark.length === 0) return null;
  return (
    <div className="banner fam-trouble">
      <Icon name="offline" size={20} />
      <p className="banner-main">
        {dark.length === 1
          ? `${dark[0].name} was last online ${ago(dark[0].last_seen)}. If it's switched off, that's fine — it keeps counting.`
          : `${dark.length} computers are offline. If they're switched off, that's fine — they keep counting.`}
      </p>
      <Link to="/computers" className="btn btn-quiet btn-sm">
        See computers
      </Link>
    </div>
  );
}

export function Family() {
  const { devices, children, requests, error, loading, reload } = useFamily();
  const [sweeping, setSweeping] = useState(false);
  const [adding, setAdding] = useState(false);
  const hour = new Date().getHours();
  const greeting = hour < 11 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
  // Who needs you floats up: an ask, then paused, then out of time.
  const score = (c: FamilyChild) => (c.pending_requests > 0 ? 0 : c.paused ? 1 : minutesLeft(c) === 0 ? 2 : 3);
  const sorted = [...children].sort((a, b) => score(a) - score(b));

  return (
    <div className="page fam" data-sweeping={sweeping}>
      <PageHead
        eyebrow="Family"
        title={greeting}
        sub={loading && !devices ? " " : familyVerdict(children)}
        actions={
          children.length > 0 && (
            <Button icon="add" onClick={() => setAdding(true)}>
              Add a person
            </Button>
          )
        }
      />
      {error && (
        <div className="banner banner-stop fam-banner" role="alert">
          <Icon name="warning" size={20} />
          <p className="banner-main">{devices ? "Couldn't refresh — this is how things looked a moment ago." : "Couldn't load your family."}</p>
          <Button size="sm" variant="quiet" icon="refresh" onClick={() => void reload()}>
            Try again
          </Button>
        </div>
      )}
      {children.length > 0 && (
        <PauseEverything people={children.map((c) => c.id)} allPaused={children.every((c) => c.paused)} onSweep={setSweeping} onDone={reload} />
      )}
      {devices && <Offline devices={devices} />}
      {loading && !devices ? (
        <ul className="people" aria-busy="true" aria-label="Loading the family">
          {[0, 1].map((i) => (
            <li key={i} className="pc card">
              <span className="wait" style={{ width: "60%", height: 64 }} />
            </li>
          ))}
        </ul>
      ) : children.length === 0 ? (
        !error && (
          <div className="fr card">
            <Mark size={48} />
            <h2 className="fr-title">Who are you looking after?</h2>
            <p className="fr-lede">Add each person, then set up their computer — the computer asks you whose each login is.</p>
            <div className="fr-actions">
              <Button icon="add" onClick={() => setAdding(true)}>
                Add a person
              </Button>
              <Link to="/computers" className={buttonClass("secondary")}>
                <Icon name="laptop" size={18} />
                Add a computer
              </Link>
            </div>
          </div>
        )
      ) : (
        <ul className="people">
          {sorted.map((c) => (
            <PersonCard key={c.key} child={c} asks={requests.filter((r) => r.account_id === c.id)} />
          ))}
        </ul>
      )}
      <AddPerson open={adding} onClose={() => setAdding(false)} />
    </div>
  );
}
