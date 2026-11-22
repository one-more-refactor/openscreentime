// A PERSON, TODAY — the ring and time left, asks answered here, Pause,
// "Unlock until…", "+15 / +30 min", where the time went (apps), their computers.
// Calls: POST /api/members/{id}/pause|override|grant, GET /api/usage/where, /api/catalog, /api/asks/{id}/*.
import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import * as api from "../api";
import type { Catalog } from "../types";
import { useFamily, minutesLeft, ringTarget } from "../lib/family";
import { stopSentence, wallTime } from "../lib/day";
import { parseHm } from "../lib/schedule";
import { ago, duration, durationShort } from "../lib/format";
import { useCountUp } from "../lib/useCountUp";
import { Ring, RingNumber } from "../components/Ring";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { Modal } from "../components/Modal";
import { WhereTheTime } from "../components/WhereTheTime";
import { AskRow } from "./Family";
import { TimeField } from "./PersonRules";
import type { PersonCtx } from "./Person";

const HERO = 152;

/** Where "+N min" lands: the next stop moves N minutes later (now, if stopped).
 * "15:40" on the computer's clock, or null when nothing stops them soon or
 * they're paused (the server works that out without the pause). */
export function moreTimeUntil(c: PersonCtx["child"], minutes: number, now = Date.now()): string | null {
  if (c.paused) return null;
  const base = c.rules.allowed ? (c.rules.stop_at ? Date.parse(c.rules.stop_at) : NaN) : now;
  if (Number.isNaN(base)) return null;
  return wallTime(base + minutes * 60_000, c.utc_offset_secs).hm;
}

/** The next time the browser's clock reads `hm` (today, or tomorrow if it passed). */
export function nextAt(hm: string, now = new Date()): Date | null {
  const m = parseHm(hm);
  if (m === null) return null;
  const t = new Date(now);
  t.setHours(Math.floor(m / 60), m % 60, 0, 0);
  if (t <= now) t.setDate(t.getDate() + 1);
  return t;
}

/** "Unlock until …": free of the limit, bedtime and hours until then. */
function UnlockSheet({ ctx, onClose }: { ctx: PersonCtx; onClose: () => void }) {
  const { child, change } = ctx;
  const [until, setUntil] = useState("20:00");
  const at = nextAt(until);
  const set = (d: Date | null, done: string) => {
    onClose();
    void change(done, () => api.setOverride(child.id, d ? d.toISOString() : null));
  };
  const inMinutes = (m: number) => new Date(Date.now() + m * 60_000);
  return (
    <Modal open onClose={onClose} title={`Unlock ${child.name}`}>
      <div className="stack">
        <p className="dialog-lede">Their screen stays on until then, whatever the limit, bedtime or allowed hours say. Pause still wins.</p>
        <div className="pills" role="group" aria-label="For how long">
          {[30, 60, 120].map((m) => (
            <button key={m} type="button" className="pill" onClick={() => set(inMinutes(m), `${child.name} is unlocked for ${duration(m)}.`)}>
              For {duration(m)}
            </button>
          ))}
        </div>
        <form
          className="pp-edit"
          onSubmit={(e) => {
            e.preventDefault();
            if (at) set(at, `${child.name} is unlocked until ${until}.`);
          }}
        >
          <span className="meta">Until</span>
          <TimeField label="Unlock until" value={until} onChange={setUntil} />
          <Button size="sm" type="submit" disabled={!at}>
            Unlock
          </Button>
        </form>
        {child.override_until && (
          <Button variant="quiet" onClick={() => set(null, `${child.name}'s rules apply again.`)}>
            End the unlock now
          </Button>
        )}
      </div>
    </Modal>
  );
}

export function PersonToday({ ctx }: { ctx: PersonCtx }) {
  const { child, busy, change } = ctx;
  const fam = useFamily();
  const [unlocking, setUnlocking] = useState(false);
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  useEffect(() => {
    api.getCatalog().then(setCatalog, () => setCatalog(null));
  }, []);

  const name = child.name;
  const left = minutesLeft(child);
  const used = child.used_minutes;
  const shown = useCountUp(left ?? used);
  const target = ringTarget(used, left);
  const frac = target === null ? null : target > 0 ? used / target : 1;
  const asks = fam.requests.filter((r) => r.account_id === child.id);
  const next = child.paused ? "Paused by you. Their time keeps until you resume." : stopSentence(child.rules, "they");

  return (
    <>
      <section className="pp-hero card" aria-label="Today">
        <Ring
          size={HERO}
          used={frac}
          minutesLeft={left}
          paused={child.paused}
          label={left === null ? `${duration(used)} used today, no limit set` : `${duration(used)} used, ${duration(left)} left`}
        >
          <RingNumber size={HERO} value={durationShort(shown)} unit={left === null ? "min today" : shown >= 60 && shown % 60 === 0 ? "left" : "min left"} />
        </Ring>
        <div className="pp-hero-main">
          <p className="pp-big num">
            {duration(used)} used today{" "}
            <small>
              {child.limit_minutes !== null ? `of ${duration(child.limit_minutes)}` : "· no limit set"}
              {child.earned_minutes > 0 && ` · ${child.earned_minutes} min more given`}
            </small>
          </p>
          {next && <p className="pp-next">{next}</p>}
          {asks.map((a) => (
            <AskRow key={a.id} ask={a} name={name} className="pp-req" />
          ))}
          <div className="pp-actions">
            {child.paused ? (
              <Button variant="secondary" icon="play" disabled={busy} onClick={() => void change(`${name} is back on.`, () => api.pause(child.id, false))}>
                Resume
              </Button>
            ) : (
              <Button variant="secondary" icon="pause" disabled={busy} onClick={() => void change(`${name} is paused.`, () => api.pause(child.id, true))}>
                Pause
              </Button>
            )}
            <Button variant="secondary" icon="unlock" disabled={busy} onClick={() => setUnlocking(true)}>
              {child.override_until ? `Unlocked until ${wallTime(Date.parse(child.override_until), child.utc_offset_secs).hm}` : "Unlock until…"}
            </Button>
            {[15, 30].map((m) => {
              const until = moreTimeUntil(child, m);
              return (
                <Button
                  key={m}
                  variant="secondary"
                  icon={m === 15 ? "give-time" : undefined}
                  disabled={busy}
                  onClick={() => void change(until ? `${name} gets ${m} more minutes — screens stop at ${until}.` : `Gave ${name} ${m} more minutes.`, () => api.grant(child.id, m))}
                >
                  +{m} min{until && ` — stops at ${until}`}
                </Button>
              );
            })}
          </div>
        </div>
      </section>

      <WhereTheTime accountId={child.id} catalog={catalog} refreshKey={used} />

      <section className="section">
        <div className="section-head">
          <h2 className="h2">Their computers</h2>
        </div>
        <div className="card">
          {child.devices.length === 0 ? (
            <div className="row">
              <Icon name="laptop" size={20} className="row-ic" />
              <p className="row-main row-sub">No computer yet — set one up and say this login is {name}'s.</p>
              <Link to="/computers" className="btn btn-secondary btn-sm">
                Add a computer
              </Link>
            </div>
          ) : (
            <ul className="rows pp-devices">
              {child.devices.map((d) => {
                const full = fam.devices?.find((x) => x.id === d.id);
                return (
                  <li key={d.id} className="row" data-state={d.status}>
                    <span className="pp-dev-ic">
                      <Icon name={d.status === "offline" ? "offline" : "laptop"} size={20} />
                    </span>
                    <div className="row-main">
                      <p className="row-title">{d.name}</p>
                      <p className="row-sub">{d.status === "online" ? "Online" : `Offline — last online ${ago(full?.last_seen)}. It keeps counting.`}</p>
                    </div>
                    {d.locked && <span className="tag">Locked</span>}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
        <p className="meta">Each computer's unlock code is under Computers.</p>
      </section>
      {unlocking && <UnlockSheet ctx={ctx} onClose={() => setUnlocking(false)} />}
    </>
  );
}
