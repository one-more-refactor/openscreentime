// SETTINGS — you (and sign out), how the console looks, your passkeys, your
// recovery codes, and inviting another parent with a one-use link.
// Calls: /api/me/passkeys[/new/*|/{id}], /api/me/recovery-codes (GET, POST), POST /api/invites, /api/auth/logout.
import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import * as api from "../api";
import type { Passkey } from "../types";
import { dismissed, useSession } from "../lib/session";
import { useTheme, type ThemeMode } from "../lib/theme";
import { errMsg } from "../lib/toast";
import { ago } from "../lib/format";
import { useAsync } from "../lib/useAsync";
import { Button } from "../components/Button";
import { CopyField } from "../components/CopyField";
import { Icon } from "../components/Icon";
import { Modal } from "../components/Modal";
import { PasskeyButton } from "../components/PasskeyButton";
import { QrCode } from "../components/QrCode";
import { RecoveryCodes } from "../components/RecoveryCodes";
import { PageHead } from "../layout/PageHead";

const THEMES: { key: ThemeMode; label: string }[] = [
  { key: "light", label: "Light" },
  { key: "dark", label: "Dark" },
  { key: "system", label: "Match my system" },
];

type Status = { msg: string; error: boolean } | null;
const Note = ({ s }: { s: Status }) =>
  s && (
    <p className="hint" data-error={s.error} role="status">
      {s.msg}
    </p>
  );

function You() {
  const { me, logout } = useSession();
  const navigate = useNavigate();
  const { mode, setMode } = useTheme();
  return (
    <section className="section">
      <h2 className="h2">You</h2>
      <div className="card rows">
        <div className="row row-wrap">
          <div className="row-main">
            <p className="row-title">{me?.display_name}</p>
            <p className="row-sub">Parent · since {me ? new Date(me.created_at).toLocaleDateString() : ""}</p>
          </div>
          <div className="row-end">
            <Button size="sm" variant="secondary" icon="sign-out" onClick={() => void logout().then(() => navigate("/login", { replace: true }))}>
              Sign out
            </Button>
          </div>
        </div>
        <div className="row row-wrap">
          <div className="row-main">
            <p className="row-title" id="theme-label">
              Theme
            </p>
            <p className="row-sub">For this browser.</p>
          </div>
          <div className="row-end">
            <div className="seg" role="radiogroup" aria-labelledby="theme-label">
              {THEMES.map((t) => (
                <button key={t.key} type="button" role="radio" aria-checked={mode === t.key} className="seg-btn" onClick={() => setMode(t.key)}>
                  {t.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function Passkeys() {
  const keys = useAsync<Passkey[]>(api.listPasskeys, []);
  const [removing, setRemoving] = useState<Passkey | null>(null);
  const [status, setStatus] = useState<Status>(null);
  const list = keys.data ?? [];

  async function add() {
    setStatus(null);
    try {
      await api.addPasskey();
      keys.reload();
      setStatus({ msg: "Passkey added.", error: false });
    } catch (e) {
      if (!dismissed(e)) setStatus({ msg: errMsg(e, "The passkey wasn't added."), error: true });
    }
  }

  async function remove(k: Passkey) {
    setRemoving(null);
    try {
      await api.deletePasskey(k.id);
      keys.setData((prev) => (prev ?? []).filter((x) => x.id !== k.id));
      setStatus({ msg: `Removed ${k.nickname}.`, error: false });
    } catch (e) {
      setStatus({ msg: errMsg(e, "Couldn't remove the passkey."), error: true });
    }
  }

  return (
    <div className="card">
      <div className="card-head">
        <div>
          <p className="row-title">Passkeys</p>
          <p className="row-sub">One tap to sign in, on each phone or computer you trust.</p>
        </div>
      </div>
      <div className="rows">
        {keys.error && (
          <div className="row">
            <p className="hint" data-error="true">
              Couldn't load your passkeys: {keys.error}
            </p>
          </div>
        )}
        {list.map((k) => (
          <div className="row" key={k.id}>
            <Icon name="passkey" size={20} className="row-ic" />
            <div className="row-main">
              <p className="row-title">{k.nickname}</p>
              <p className="row-sub">
                Added {ago(k.created_at)} · {k.last_used_at ? `last used ${ago(k.last_used_at)}` : "not used yet"}
              </p>
            </div>
            <div className="row-end">
              <button
                type="button"
                className="btn-icon"
                disabled={list.length <= 1}
                title={list.length <= 1 ? "Your last passkey can't be removed — add another first" : "Remove"}
                aria-label={`Remove passkey ${k.nickname}`}
                onClick={() => setRemoving(k)}
              >
                <Icon name="remove" size={18} />
              </button>
            </div>
          </div>
        ))}
        <div className="row">
          <div className="row-main">
            <div className="settings-add">
              <PasskeyButton label="Add a passkey" onActivate={add} block={false} />
            </div>
            <Note s={status} />
          </div>
        </div>
      </div>
      <Modal
        open={!!removing}
        onClose={() => setRemoving(null)}
        title="Remove this passkey?"
        danger
        footer={
          <>
            <Button variant="quiet" onClick={() => setRemoving(null)}>
              Cancel
            </Button>
            <Button variant="danger-solid" onClick={() => removing && void remove(removing)}>
              Remove passkey
            </Button>
          </>
        }
      >
        <p className="dialog-lede">
          <strong>{removing?.nickname}</strong> won't sign you in any more.
        </p>
      </Modal>
    </div>
  );
}

function Recovery() {
  const [count, setCount] = useState<{ unused: number; total: number } | null>(null);
  const [fresh, setFresh] = useState<string[] | null>(null);
  const [asking, setAsking] = useState(false);
  const [status, setStatus] = useState<Status>(null);
  useEffect(() => {
    api.recoveryCodesStatus().then(setCount, () => setCount(null));
  }, [fresh]);

  async function make() {
    setAsking(false);
    try {
      setFresh(await api.newRecoveryCodes());
    } catch (e) {
      setStatus({ msg: errMsg(e, "Couldn't make new codes."), error: true });
    }
  }

  return (
    <div className="card rows">
      <div className="row row-wrap">
        <Icon name="key" size={20} className="row-ic" />
        <div className="row-main">
          <p className="row-title">Recovery codes</p>
          <p className="row-sub">{count ? `${count.unused} of ${count.total} left — each signs you in once if you lose your passkey.` : "For when you lose your passkey."}</p>
          <Note s={status} />
        </div>
        <div className="row-end">
          <Button size="sm" variant="secondary" onClick={() => setAsking(true)}>
            Make a new set
          </Button>
        </div>
      </div>
      <Modal
        open={asking}
        onClose={() => setAsking(false)}
        title="Make new recovery codes?"
        danger
        footer={
          <>
            <Button variant="quiet" onClick={() => setAsking(false)}>
              Cancel
            </Button>
            <Button variant="danger-solid" onClick={() => void make()}>
              Make new codes
            </Button>
          </>
        }
      >
        <p className="dialog-lede">The new codes replace the old ones: anything you printed or saved before stops working.</p>
      </Modal>
      <Modal open={!!fresh} onClose={() => setFresh(null)} title="Your new recovery codes">
        {fresh && <RecoveryCodes codes={fresh} onDone={() => setFresh(null)} />}
      </Modal>
    </div>
  );
}

function Invite() {
  const [invite, setInvite] = useState<{ url: string; expires_at: string } | null>(null);
  const [status, setStatus] = useState<Status>(null);
  async function make() {
    setStatus(null);
    try {
      setInvite(await api.createInvite());
    } catch (e) {
      setStatus({ msg: errMsg(e, "Couldn't make an invite."), error: true });
    }
  }
  return (
    <div className="card rows">
      <div className="row row-wrap">
        <Icon name="family" size={20} className="row-ic" />
        <div className="row-main">
          <p className="row-title">Another parent</p>
          <p className="row-sub">A link for them to make their own passkey. It works once, for three days.</p>
          <Note s={status} />
        </div>
        <div className="row-end">
          <Button size="sm" variant="secondary" icon="add" onClick={() => void make()}>
            Invite a parent
          </Button>
        </div>
      </div>
      <Modal open={!!invite} onClose={() => setInvite(null)} title="Invite a parent" footer={<Button onClick={() => setInvite(null)}>Done</Button>}>
        {invite && (
          <div className="stack uc-app">
            <p className="dialog-lede">Send them this link, or let them scan it with their phone. Anyone with it can join, so keep it between you.</p>
            <QrCode value={invite.url} size={196} label="Invite link" />
            <CopyField value={invite.url} label="Copy link" />
          </div>
        )}
      </Modal>
    </div>
  );
}

export function Settings() {
  return (
    <div className="page page-narrow settings">
      <PageHead title="Settings" sub="You, your passkeys, and who else looks after the family." />
      <You />
      <section className="section">
        <h2 className="h2">Signing in</h2>
        <div className="stack">
          <Passkeys />
          <Recovery />
          <Invite />
        </div>
      </section>
    </div>
  );
}
