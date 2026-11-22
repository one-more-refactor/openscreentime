// A PERSON'S RULES — each control is one field of the `Rules` document
// (rules/src/lib.rs), and each change is one save: daily limit, allowed hours
// and bedtime, blocked categories / apps / sites, per-app daily minutes, Remove.
// Calls: GET /api/catalog, PUT /api/members/{id}/policy, DELETE /api/members/{id}.
import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import * as api from "../api";
import { fullRules, type Catalog, type Rules, type Window } from "../types";
import { bedtimeProblem, describeWindow, normalizeSite, windowProblem } from "../lib/schedule";
import { duration } from "../lib/format";
import { FluentSlider } from "../components/FluentSlider";
import { AppGlyph } from "../components/AppGlyph";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { Modal } from "../components/Modal";
import { TextInput, Select } from "../components/TextInput";
import type { PersonCtx } from "./Person";

const WEEKDAYS = [1, 2, 3, 4, 5];
const WEEKEND = [0, 6];
type Save = (next: Rules, done: string) => void;

function Section({ title, sub, children }: { title: string; sub?: string; children: React.ReactNode }) {
  return (
    <section className="section">
      <div className="section-head pp-section-head">
        <h2 className="h2">{title}</h2>
        {sub && <p className="meta">{sub}</p>}
      </div>
      {children}
    </section>
  );
}

/** HH:MM, typed — 24-hour everywhere, the way every time here reads. */
export function TimeField({
  value,
  onChange,
  label,
  disabled,
}: {
  value: string;
  onChange: (v: string) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <input
      className="field pp-time num"
      inputMode="numeric"
      placeholder="HH:MM"
      maxLength={5}
      value={value}
      disabled={disabled}
      aria-label={label}
      onChange={(e) => onChange(e.target.value)}
    />
  );
}

/** A window that can be "off" (any time / no bedtime) or set, edited in place. */
function WindowRow({
  title,
  win,
  offLabel,
  clearLabel,
  setLabel,
  defaults,
  problemOf,
  busy,
  overnight = false,
  onSet,
  onClear,
}: {
  title: string;
  win: { start: string; end: string } | null;
  offLabel: string;
  clearLabel: string;
  setLabel: string;
  defaults: [string, string];
  problemOf: (start: string, end: string) => string | null;
  busy: boolean;
  /** A bedtime runs overnight by nature — no "(next day)" to say. */
  overnight?: boolean;
  onSet: (start: string, end: string) => void;
  onClear: () => void;
}) {
  const reads = (s: string, e: string) => (overnight ? `${s} – ${e === "00:00" ? "midnight" : e}` : describeWindow(s, e));
  const [editing, setEditing] = useState(false);
  const [start, setStart] = useState(win?.start ?? defaults[0]);
  const [end, setEnd] = useState(win?.end ?? defaults[1]);
  useEffect(() => {
    if (!editing) {
      setStart(win?.start ?? defaults[0]);
      setEnd(win?.end ?? defaults[1]);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [win?.start, win?.end, editing]);
  const problem = problemOf(start, end);

  return (
    <div className="row row-wrap pp-window" data-editing={editing}>
      <div className="row-main">
        <p className="row-title">{title}</p>
        <p className="row-sub num">{win ? reads(win.start, win.end) : offLabel}</p>
      </div>
      {!editing && (
        <div className="row-end">
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => setEditing(true)}>
            {win ? "Change" : setLabel}
          </Button>
          {win && (
            <Button size="sm" variant="quiet" disabled={busy} onClick={onClear}>
              {clearLabel}
            </Button>
          )}
        </div>
      )}
      {editing && (
        <form
          className="pp-edit"
          onSubmit={(e) => {
            e.preventDefault();
            if (problem) return;
            onSet(start, end);
            setEditing(false);
          }}
        >
          <TimeField label={`${title} from`} value={start} onChange={setStart} disabled={busy} />
          <span className="pp-dash">–</span>
          <TimeField label={`${title} until`} value={end} onChange={setEnd} disabled={busy} />
          <Button size="sm" type="submit" disabled={busy || problem !== null}>
            Save
          </Button>
          <Button size="sm" variant="quiet" onClick={() => setEditing(false)}>
            Cancel
          </Button>
          <p className="hint pp-edit-note" data-error={problem !== null} role={problem ? "alert" : undefined}>
            {problem ??
              (overnight
                ? `Screens off ${reads(start, end)}, every night.`
                : `Screens on ${describeWindow(start, end)}. 00:00 is midnight; hours can run past it.`)}
          </p>
        </form>
      )}
    </div>
  );
}

function DailyLimit({ rules, busy, save }: { rules: Rules; busy: boolean; save: Save }) {
  return (
    <Section title="Daily limit" sub="Screen time a day, across all their computers. More time you give moves the next stop later.">
      <div className="card card-pad pp-limit">
        <FluentSlider
          min={0}
          max={480}
          step={15}
          value={rules.daily_limit_minutes}
          disabled={busy}
          aria-label="Daily limit"
          format={(v) => (v === 0 ? "No limit" : `${duration(v)} a day`)}
          onCommit={(m) => save({ ...rules, daily_limit_minutes: m }, m === 0 ? "No daily limit now." : `Daily limit set to ${duration(m)}.`)}
        />
      </div>
    </Section>
  );
}

function Hours({ rules, busy, save }: { rules: Rules; busy: boolean; save: Save }) {
  const hours = rules.allowed_hours;
  const find = (days: number[]) => hours.find((w) => days.some((d) => w.days.includes(d))) ?? null;
  const rest = (days: number[]) => hours.filter((w) => !days.some((d) => w.days.includes(d)));
  const row = (title: string, days: number[], defaults: [string, string]) => (
    <WindowRow
      title={title}
      win={find(days)}
      offLabel="Any time"
      clearLabel="Any time"
      setLabel="Set hours"
      defaults={defaults}
      problemOf={windowProblem}
      busy={busy}
      onSet={(start, end) =>
        save({ ...rules, allowed_hours: [...rest(days), { days, start, end } satisfies Window] }, `${title}: screens on ${describeWindow(start, end)}.`)
      }
      onClear={() => save({ ...rules, allowed_hours: rest(days) }, `${title}: any time.`)}
    />
  );
  return (
    <Section title="When screens can be on" sub="Any time means no restriction. Bedtime turns screens off every night, whatever time is left.">
      <div className="card">
        {row("School days", WEEKDAYS, ["15:00", "19:00"])}
        {row("Weekend", WEEKEND, ["09:00", "19:00"])}
        <WindowRow
          title="Bedtime"
          win={rules.bedtime}
          offLabel="No bedtime"
          clearLabel="No bedtime"
          setLabel="Set a bedtime"
          defaults={["20:00", "07:00"]}
          problemOf={bedtimeProblem}
          busy={busy}
          overnight
          onSet={(start, end) => save({ ...rules, bedtime: { start, end } }, `Bedtime ${start} – ${end}.`)}
          onClear={() => save({ ...rules, bedtime: null }, "No bedtime now.")}
        />
      </div>
    </Section>
  );
}

const toggle = (list: string[], id: string) => (list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);

/** One blocklist: categories, apps, sites by name. Everything else works. */
function Blocked({ rules, catalog, busy, save }: { rules: Rules; catalog: Catalog | null; busy: boolean; save: Save }) {
  const [showAll, setShowAll] = useState(false);
  const [draft, setDraft] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const cats = catalog?.categories ?? [];
  const covered = (a: { category: string }) => rules.blocked_categories.includes(a.category);
  const isOn = (a: { id: string; category: string }) => covered(a) || rules.blocked_apps.includes(a.id);
  const apps = [...(catalog?.apps ?? [])].sort((a, b) => Number(!isOn(a)) - Number(!isOn(b)));
  const FOLD = 12;

  function addSite(e: React.FormEvent) {
    e.preventDefault();
    const n = normalizeSite(draft);
    if ("problem" in n) return setProblem(n.problem);
    setProblem(null);
    setDraft("");
    if (!rules.blocked_sites.includes(n.site)) save({ ...rules, blocked_sites: [...rules.blocked_sites, n.site] }, `${n.site} is blocked.`);
  }

  return (
    <Section title="Blocked" sub="Everything works unless it's here. Sites are blocked with all their subdomains, on every computer of theirs.">
      <div className="card card-pad pp-blocked">
        {!catalog && <p className="meta">Loading the list of apps…</p>}
        {cats.length > 0 && (
          <div className="pp-block-group">
            <h3 className="wt-h">Categories</h3>
            <div className="pp-chips" role="group" aria-label="Categories">
              {cats.map((c) => {
                const on = rules.blocked_categories.includes(c.id);
                return (
                  <button
                    key={c.id}
                    type="button"
                    className="blk"
                    aria-pressed={on}
                    disabled={busy}
                    title={c.blurb}
                    onClick={() => save({ ...rules, blocked_categories: toggle(rules.blocked_categories, c.id) }, on ? `${c.name}: allowed again.` : `${c.name}: blocked.`)}
                  >
                    {on && <Icon name="block" size={14} />}
                    {c.name}
                  </button>
                );
              })}
            </div>
          </div>
        )}
        {apps.length > 0 && (
          <div className="pp-block-group">
            <h3 className="wt-h">Apps</h3>
            <div className="pp-apps" role="group" aria-label="Apps">
              {(showAll ? apps : apps.slice(0, FOLD)).map((a) => {
                const via = covered(a);
                const on = isOn(a);
                const catName = cats.find((c) => c.id === a.category)?.name ?? a.category;
                return (
                  <button
                    key={a.id}
                    type="button"
                    className="pp-app"
                    aria-pressed={on}
                    data-covered={via}
                    disabled={busy || via}
                    title={via ? `Blocked with ${catName}` : on ? `Allow ${a.name}` : `Block ${a.name}`}
                    onClick={() => save({ ...rules, blocked_apps: toggle(rules.blocked_apps, a.id) }, on ? `${a.name} is allowed again.` : `${a.name} is blocked.`)}
                  >
                    <AppGlyph id={a.id} name={a.name} />
                    <span className="pp-app-name">{a.name}</span>
                    <span className="pp-app-state">{via ? `With ${catName.toLowerCase()}` : on ? "Blocked" : "Allowed"}</span>
                  </button>
                );
              })}
            </div>
            {apps.length > FOLD && (
              <Button size="sm" variant="quiet" icon={showAll ? "chevron-down" : "chevron-right"} onClick={() => setShowAll((s) => !s)}>
                {showAll ? "Fewer apps" : `All ${apps.length} apps`}
              </Button>
            )}
          </div>
        )}
        <div className="pp-block-group">
          <h3 className="wt-h">Sites</h3>
          {rules.blocked_sites.length > 0 && (
            <ul className="pp-chips" aria-label="Blocked sites">
              {rules.blocked_sites.map((s) => (
                <li key={s} className="chip">
                  <Icon name="globe" size={14} />
                  {s}
                  <button
                    type="button"
                    className="chip-x"
                    disabled={busy}
                    aria-label={`Allow ${s} again`}
                    onClick={() => save({ ...rules, blocked_sites: rules.blocked_sites.filter((x) => x !== s) }, `${s} is allowed again.`)}
                  >
                    <Icon name="close" size={14} />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <form className="pp-add-site" onSubmit={addSite}>
            <TextInput
              aria-label="Block a site by name"
              placeholder="Block a site by name, e.g. example.com"
              value={draft}
              disabled={busy}
              error={problem}
              onChange={(e) => {
                setDraft(e.target.value);
                setProblem(null);
              }}
            />
            <Button type="submit" variant="secondary" icon="block" disabled={busy || !draft.trim()}>
              Block
            </Button>
          </form>
        </div>
      </div>
    </Section>
  );
}

/** Per-app daily minutes: after that long the app is blocked until tomorrow. */
function AppLimits({ rules, catalog, busy, save }: { rules: Rules; catalog: Catalog | null; busy: boolean; save: Save }) {
  const [pick, setPick] = useState("");
  const name = (id: string) => catalog?.apps.find((a) => a.id === id)?.name ?? id;
  const limits = Object.entries(rules.app_limits);
  const free = (catalog?.apps ?? []).filter((a) => !(a.id in rules.app_limits) && !rules.blocked_apps.includes(a.id) && !rules.blocked_categories.includes(a.category));
  const put = (id: string, m: number | null, done: string) => {
    const next = { ...rules.app_limits };
    if (m === null) delete next[id];
    else next[id] = Math.min(480, Math.max(15, m));
    save({ ...rules, app_limits: next }, done);
  };
  return (
    <Section title="Time for one app" sub="A daily allowance for an app. When it's used up, that app is blocked until tomorrow.">
      <div className="card">
        {limits.map(([id, m]) => (
          <div key={id} className="row">
            <AppGlyph id={id} name={name(id)} size={30} />
            <div className="row-main">
              <p className="row-title">{name(id)}</p>
              <p className="row-sub num">{duration(m)} a day</p>
            </div>
            <div className="row-end">
              <Button size="sm" variant="secondary" aria-label={`Less time for ${name(id)}`} disabled={busy || m <= 15} onClick={() => put(id, m - 15, `${name(id)}: ${duration(m - 15)} a day.`)}>
                −15
              </Button>
              <Button size="sm" variant="secondary" aria-label={`More time for ${name(id)}`} disabled={busy || m >= 480} onClick={() => put(id, m + 15, `${name(id)}: ${duration(m + 15)} a day.`)}>
                +15
              </Button>
              <button type="button" className="btn-icon btn-icon-sm" aria-label={`No limit for ${name(id)}`} disabled={busy} onClick={() => put(id, null, `${name(id)}: no limit of its own.`)}>
                <Icon name="remove" size={18} />
              </button>
            </div>
          </div>
        ))}
        <form
          className="row pp-add-task"
          onSubmit={(e) => {
            e.preventDefault();
            if (pick) put(pick, 60, `${name(pick)}: 1 h a day.`);
            setPick("");
          }}
        >
          <Select aria-label="An app" value={pick} onChange={(e) => setPick(e.target.value)} disabled={busy || free.length === 0}>
            <option value="">Choose an app…</option>
            {free.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </Select>
          <Button type="submit" variant="secondary" icon="add" disabled={busy || !pick}>
            Add
          </Button>
        </form>
      </div>
    </Section>
  );
}

/** The one irreversible thing on the page — quiet until reached for. */
function Remove({ ctx }: { ctx: PersonCtx }) {
  const { child, busy, change } = ctx;
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState("");
  return (
    <section className="section pp-danger">
      <div className="card">
        <div className="row row-wrap">
          <div className="row-main">
            <p className="row-title">Remove {child.name}</p>
            <p className="row-sub">
              Deletes them, their rules and their history. Their logins stay on the computers, unmanaged.
            </p>
          </div>
          <div className="row-end">
            <Button
              size="sm"
              variant="danger"
              icon="remove"
              disabled={busy}
              onClick={() => {
                setTyped("");
                setOpen(true);
              }}
            >
              Remove {child.name}
            </Button>
          </div>
        </div>
      </div>
      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title={`Remove ${child.name}?`}
        danger
        footer={
          <>
            <Button variant="quiet" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <Button
              variant="danger-solid"
              disabled={busy || typed.trim() !== child.name}
              onClick={() => {
                setOpen(false);
                void change(`${child.name} was removed.`, async () => {
                  await api.deleteMember(child.id);
                  navigate("/");
                });
              }}
            >
              Remove {child.name}
            </Button>
          </>
        }
      >
        <div className="stack">
          <p className="dialog-lede">
            This deletes {child.name}, their rules and their history. It can't be undone. Their logins stay on the
            computers, unmanaged — no limits there from the next sync.
          </p>
          <TextInput
            label={`Type ${child.name} to confirm`}
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            autoComplete="off"
          />
        </div>
      </Modal>
    </section>
  );
}

export function PersonRules({ ctx }: { ctx: PersonCtx }) {
  const { child, busy, change } = ctx;
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  useEffect(() => {
    api.getCatalog().then(setCatalog, () => setCatalog(null));
  }, []);
  const rules = fullRules(child.policy);
  const save: Save = (next, done) => void change(`${done} It reaches their computer within 15 seconds.`, () => api.setRules(child.id, next));
  return (
    <>
      <DailyLimit rules={rules} busy={busy} save={save} />
      <Hours rules={rules} busy={busy} save={save} />
      <Blocked rules={rules} catalog={catalog} busy={busy} save={save} />
      <AppLimits rules={rules} catalog={catalog} busy={busy} save={save} />
      <Remove ctx={ctx} />
    </>
  );
}
