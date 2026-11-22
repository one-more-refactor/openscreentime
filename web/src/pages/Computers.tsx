// COMPUTERS — one card per paired computer: online or not, which login is
// which person (admins greyed: never managed), its unlock code, rename and
// remove. "Add a computer" shows the install line and `sudo ost pair`.
// Calls: GET /api/devices, /api/members, PATCH|DELETE /api/devices/{id}, POST /api/device-users/{id}/assign-account, unlock-code[/rotate].
import { useCallback, useEffect, useState } from "react";
import * as api from "../api";
import type { Device, DeviceUser, Member } from "../types";
import { useToast, errMsg } from "../lib/toast";
import { familyChanged } from "../lib/family";
import { ago, duration } from "../lib/format";
import { Button } from "../components/Button";
import { CopyField } from "../components/CopyField";
import { Icon } from "../components/Icon";
import { Modal } from "../components/Modal";
import { TextInput } from "../components/TextInput";
import { UnlockCodePanel } from "../components/UnlockCodePanel";
import { PageHead } from "../layout/PageHead";

/** The two lines that put a computer in the family. */
export function installLines(origin = window.location.origin): [string, string] {
  const sh = `${origin}/install.sh`;
  return [`(wget -qO- ${sh} || curl -fsSL ${sh}) | sudo sh`, `sudo ost pair --server ${origin}`];
}

function AddComputer({ onClose }: { onClose: () => void }) {
  const [install, pair] = installLines();
  return (
    <Modal open onClose={onClose} title="Add a computer" footer={<Button onClick={onClose}>Done</Button>}>
      <div className="stack">
        <p className="dialog-lede">On that computer (Debian or Ubuntu), open a Terminal as someone who can use sudo. First install it:</p>
        <CopyField value={install} label="Copy" />
        <p className="dialog-lede">Then connect it to your family:</p>
        <CopyField value={pair} label="Copy" />
        <p className="hint">
          <code>sudo ost pair</code> shows a link and a QR code. Open it here or on your phone, sign in, and say whose each login
          is. Admin logins are never managed, so you can't lock yourself out.
        </p>
        {window.location.protocol === "http:" && (
          <p className="hint" data-error="true">
            This console isn't on https: fine for trying it out at home, not across the internet.
          </p>
        )}
      </div>
    </Modal>
  );
}

function Login({ u, people, onChanged }: { u: DeviceUser; people: Member[]; onChanged: () => void }) {
  const { toast } = useToast();
  const label = u.display_name || u.os_username;
  if (!u.manageable) {
    return (
      <div className="cmp-who-row" data-admin="true">
        <code className="cmp-who-login">{u.os_username}</code>
        <span className="pair-admin">admin — can't be managed</span>
      </div>
    );
  }
  async function assign(id: string) {
    try {
      await api.assignLogin(u.id, id || null);
      toast(id ? `${label} is ${people.find((p) => p.id === id)?.display_name} now.` : `${label} isn't managed now.`);
      onChanged();
      familyChanged();
    } catch (e) {
      toast(errMsg(e, "That didn't work."), "crit");
    }
  }
  return (
    <div className="cmp-who-row">
      <label className="cmp-who-login" htmlFor={`who-${u.id}`}>
        <code>{u.os_username}</code>
      </label>
      <select id={`who-${u.id}`} className="field field-select" value={u.account_id ?? ""} onChange={(e) => void assign(e.target.value)}>
        <option value="">Not managed</option>
        {people.map((p) => (
          <option key={p.id} value={p.id}>
            {p.display_name}
          </option>
        ))}
      </select>
      <span className="meta num">{u.used_minutes_today > 0 ? duration(u.used_minutes_today) : ""}</span>
    </div>
  );
}

function ComputerCard({ d, people, onChanged }: { d: Device; people: Member[]; onChanged: () => void }) {
  const { toast } = useToast();
  const [renaming, setRenaming] = useState(false);
  const [newName, setNewName] = useState(d.name);
  const [removing, setRemoving] = useState(false);

  async function run(done: string, fn: () => Promise<unknown>) {
    try {
      await fn();
      toast(done);
      onChanged();
      familyChanged();
    } catch (e) {
      toast(errMsg(e, "That didn't work."), "crit");
    }
  }

  return (
    <li className="cmp card" data-state={d.status}>
      <div className="cmp-hd">
        <span className="cmp-ic" aria-hidden="true">
          <Icon name={d.status === "online" ? "laptop" : "offline"} size={22} />
        </span>
        <div className="cmp-who-main">
          {renaming ? (
            <form
              className="cmp-rename"
              onSubmit={(e) => {
                e.preventDefault();
                setRenaming(false);
                if (newName.trim() && newName.trim() !== d.name) void run(`Renamed to ${newName.trim()}.`, () => api.renameDevice(d.id, newName.trim()));
              }}
            >
              <TextInput aria-label="Computer name" value={newName} onChange={(e) => setNewName(e.target.value)} autoFocus maxLength={64} />
              <Button type="submit" size="sm">
                Save
              </Button>
            </form>
          ) : (
            <h2 className="cmp-name">{d.name}</h2>
          )}
          <p className="cmp-meta">
            {d.hostname} · {d.status === "online" ? "online now" : `last online ${ago(d.last_seen)}`}
          </p>
        </div>
        <span className={`tag${d.status === "online" ? " tag-ok" : ""}`}>{d.status === "online" ? "Online" : "Offline"}</span>
      </div>

      <div className="cmp-who">
        <p className="label">Who's who</p>
        {d.users.length === 0 ? <p className="meta">No logins reported yet.</p> : d.users.map((u) => <Login key={u.id} u={u} people={people} onChanged={onChanged} />)}
      </div>

      <UnlockCodePanel deviceId={d.id} name={d.name} />

      <div className="cmp-manage">
        <Button size="sm" variant="quiet" icon="edit" onClick={() => setRenaming(true)}>
          Rename
        </Button>
        <Button size="sm" variant="danger" icon="remove" onClick={() => setRemoving(true)}>
          Remove
        </Button>
        <span className="meta">Version {d.agent_version || "—"}</span>
      </div>

      <Modal
        open={removing}
        onClose={() => setRemoving(false)}
        title={`Remove ${d.name}?`}
        danger
        footer={
          <>
            <Button variant="quiet" onClick={() => setRemoving(false)}>
              Cancel
            </Button>
            <Button variant="danger-solid" onClick={() => (setRemoving(false), void run(`${d.name} was removed.`, () => api.deleteDevice(d.id)))}>
              Remove
            </Button>
          </>
        }
      >
        <p className="dialog-lede">
          It stops hearing from this server at once and keeps its last rules. To take OpenScreenTime off it completely, run{" "}
          <code>sudo ost uninstall</code> there — that gives every login back exactly as it was.
        </p>
      </Modal>
    </li>
  );
}

export function Computers() {
  const [devices, setDevices] = useState<Device[] | null>(null);
  const [people, setPeople] = useState<Member[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);

  const load = useCallback(async () => {
    try {
      const [d, p] = await Promise.all([api.listDevices(), api.listMembers()]);
      setDevices(d);
      setPeople(p);
      setError(null);
    } catch (e) {
      setError(errMsg(e, "Couldn't load the computers."));
    }
  }, []);

  useEffect(() => {
    void load();
    const t = setInterval(() => void load(), 30_000);
    return () => clearInterval(t);
  }, [load]);

  const list = devices ?? [];
  const off = list.filter((d) => d.status === "offline");
  const verdict = !devices
    ? " "
    : list.length === 0
      ? "No computers yet."
      : off.length === 0
        ? "Every computer is online."
        : off.length === 1
          ? `${off[0].name} is offline — it keeps counting and catches up when it's back.`
          : `${off.length} computers are offline — they keep counting and catch up when they're back.`;

  return (
    <div className="page cmps">
      <PageHead
        title="Computers"
        sub={verdict}
        actions={
          <Button icon="add" onClick={() => setAdding(true)}>
            Add a computer
          </Button>
        }
      />
      {error && (
        <div className="banner banner-stop cmps-banner" role="alert">
          <Icon name="warning" size={20} />
          <p className="banner-main">{error}</p>
          <Button size="sm" variant="quiet" icon="refresh" onClick={() => void load()}>
            Try again
          </Button>
        </div>
      )}
      {devices && list.length === 0 ? (
        <div className="cmps-empty">
          <Icon name="laptop" size={32} />
          <p>No computers yet. Install OpenScreenTime on one and pair it — it shows up here.</p>
          <Button icon="add" onClick={() => setAdding(true)}>
            Add a computer
          </Button>
        </div>
      ) : (
        <ul className="cmp-list">
          {list.map((d) => (
            <ComputerCard key={d.id} d={d} people={people} onChanged={() => void load()} />
          ))}
        </ul>
      )}
      {adding && <AddComputer onClose={() => setAdding(false)} />}
    </div>
  );
}
