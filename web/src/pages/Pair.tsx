// PAIR — `sudo ost pair` opened this: name the computer, then say whose each
// login is (someone in the family, a new person, or not managed). Admin
// logins are shown greyed: admins are never managed. Then a done screen.
// Calls: GET /api/pair/{code}, GET /api/members, POST /api/members, POST /api/pair/{code}.
import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import * as api from "../api";
import type { Member, Pairing } from "../types";
import { sentence } from "../lib/format";
import { familyChanged } from "../lib/family";
import { Button, buttonClass } from "../components/Button";
import { Icon } from "../components/Icon";
import { TextInput } from "../components/TextInput";
import { Door } from "./Login";

/** Per login: a person's id, "new" (with a name), or "" for not managed. */
type Choice = { pick: string; newName: string };

const titled = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export function Pair() {
  const { code = "" } = useParams();
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [people, setPeople] = useState<Member[]>([]);
  const [name, setName] = useState("");
  const [choices, setChoices] = useState<Record<number, Choice>>({});
  const [done, setDone] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void Promise.all([api.getPairing(code), api.listMembers()])
      .then(([p, members]) => {
        setPairing(p);
        setPeople(members);
        setName(p.hostname);
        const first: Record<number, Choice> = {};
        for (const l of p.logins.filter((l) => l.manageable)) {
          const label = l.full_name || titled(l.name);
          const match = members.find((m) => [l.name, l.full_name].some((n) => n && n.toLowerCase() === m.display_name.toLowerCase()));
          first[l.uid] = { pick: match?.id ?? "new", newName: label };
        }
        setChoices(first);
      })
      .catch((e) =>
        setError(
          e instanceof api.ApiError && e.status === 410
            ? "This code has expired. Run sudo ost pair on the computer again."
            : e instanceof api.ApiError && e.status === 404
              ? "There's no computer waiting with this code. Check the link, or run sudo ost pair again."
              : "Couldn't load this computer.",
        ),
      );
  }, [code]);

  const set = (uid: number, patch: Partial<Choice>) => setChoices((c) => ({ ...c, [uid]: { ...c[uid], ...patch } }));

  async function claim() {
    if (!pairing || busy) return;
    setBusy(true);
    setError(null);
    try {
      const logins = [];
      for (const l of pairing.logins.filter((l) => l.manageable)) {
        const c = choices[l.uid];
        let person: string | null = c.pick || null;
        if (c.pick === "new") person = (await api.createMember(c.newName.trim() || titled(l.name))).id;
        logins.push({ uid: l.uid, person_id: person });
      }
      const { device } = await api.claimPairing(code, name.trim(), logins);
      familyChanged();
      setDone(device.name);
    } catch (e) {
      setError(e instanceof Error ? sentence(e.message) : "That didn't work. Try again.");
    } finally {
      setBusy(false);
    }
  }

  if (done) {
    return (
      <Door wide>
        <div className="signin-form approve">
          <span className="approve-done" data-yes="true">
            <Icon name="check" size={28} />
          </span>
          <h1 className="signin-title">{done} is set up</h1>
          <p className="signin-sub">The computer finishes on its own in a few seconds — you can close the terminal there.</p>
          <Link to="/" className={buttonClass("primary", "md", true)}>
            See the family
          </Link>
        </div>
      </Door>
    );
  }

  if (!pairing) return <Door wide>{<p className="signin-sub">{error ?? "Loading…"}</p>}</Door>;
  if (pairing.claimed) {
    return (
      <Door wide>
        <h1 className="signin-title">Already set up</h1>
        <p className="signin-sub">This computer was set up a moment ago. It's under Computers.</p>
        <Link to="/computers" className={buttonClass("secondary", "md", true)}>
          See computers
        </Link>
      </Door>
    );
  }

  return (
    <Door wide>
      <form
        className="signin-form"
        onSubmit={(e) => {
          e.preventDefault();
          void claim();
        }}
      >
        <h1 className="signin-title">Set up {pairing.hostname}</h1>
        <p className="signin-sub">Give it a name, then say whose each login is.</p>
        <TextInput label="What should it be called?" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} placeholder="e.g. Living room PC" />
        <ul className="pair-logins">
          {pairing.logins.map((l) =>
            !l.manageable ? (
              <li key={l.uid} className="pair-login" data-admin="true">
                <Icon name="lock" size={18} />
                <span className="pair-who">
                  <b>{l.full_name || l.name}</b> <code>{l.name}</code>
                </span>
                <span className="pair-admin">admin — can't be managed</span>
              </li>
            ) : (
              <li key={l.uid} className="pair-login">
                <Icon name="person" size={18} />
                <span className="pair-who">
                  <b>{l.full_name || l.name}</b> <code>{l.name}</code>
                </span>
                <select
                  className="field field-select"
                  aria-label={`Whose is ${l.name}?`}
                  value={choices[l.uid]?.pick ?? ""}
                  onChange={(e) => set(l.uid, { pick: e.target.value })}
                >
                  {people.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.display_name}
                    </option>
                  ))}
                  <option value="new">A new person…</option>
                  <option value="">Not managed</option>
                </select>
                {choices[l.uid]?.pick === "new" && (
                  <TextInput
                    className="pair-new"
                    aria-label={`Name for ${l.name}`}
                    value={choices[l.uid].newName}
                    onChange={(e) => set(l.uid, { newName: e.target.value })}
                    maxLength={64}
                  />
                )}
              </li>
            ),
          )}
        </ul>
        <p className="hint">Not managed means no limits there. Admin logins never are — so a parent can't be locked out.</p>
        <Button type="submit" block disabled={busy || !name.trim()}>
          {busy ? "Setting up…" : "Set it up"}
        </Button>
        {error && (
          <p className="hint" data-error="true" role="alert">
            {error}
          </p>
        )}
      </form>
    </Door>
  );
}
