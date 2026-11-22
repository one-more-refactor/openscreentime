// ============================================================================
// One computer's unlock code. The 6-digit code (TOTP, 30 s) is typed on the
// computer — `ost code 123456` — and gives time there even with no internet.
// Read it here when you need it, or put it in an authenticator app once with
// the QR code. Replacing it makes every old code (and app entry) stop working
// once the computer syncs.
// ============================================================================
import { useCallback, useEffect, useState } from "react";
import * as api from "../api";
import type { UnlockCode } from "../types";
import { errMsg } from "../lib/toast";
import { Button } from "./Button";
import { CopyField } from "./CopyField";
import { Modal } from "./Modal";
import { QrCode } from "./QrCode";

/** The code as it reads aloud: "123 456". */
const spaced = (code: string) => (code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code);

export function UnlockCodePanel({ deviceId, name }: { deviceId: string; name: string }) {
  const [showing, setShowing] = useState(false);
  const [code, setCode] = useState<UnlockCode | null>(null);
  const [left, setLeft] = useState(0);
  const [app, setApp] = useState(false);
  const [replacing, setReplacing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<{ msg: string; crit: boolean } | null>(null);

  const load = useCallback(async () => {
    try {
      const c = await api.getUnlockCode(deviceId);
      setCode(c);
      setLeft(c.seconds_left);
    } catch (e) {
      setStatus({ msg: errMsg(e, "Couldn't read the unlock code."), crit: true });
    }
  }, [deviceId]);

  useEffect(() => {
    if (showing || app) void load();
  }, [showing, app, load]);

  // Count down, and read the next code when this one rolls over.
  useEffect(() => {
    if (!showing || !code) return;
    const t = setInterval(() => setLeft((s) => (s <= 1 ? (void load(), 0) : s - 1)), 1000);
    return () => clearInterval(t);
  }, [showing, code, load]);

  async function replace() {
    setReplacing(false);
    setBusy(true);
    try {
      const c = await api.rotateUnlockCode(deviceId);
      setCode(c);
      setLeft(c.seconds_left);
      setStatus({ msg: "New unlock code. The old one stops working once the computer checks in.", crit: false });
    } catch (e) {
      setStatus({ msg: errMsg(e, "Couldn't replace the unlock code."), crit: true });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="uc">
      <div className="uc-head">
        <div className="uc-who">
          <p className="uc-name">Unlock code</p>
          <p className="uc-meta">Type it on {name}: it gives 30 minutes, even offline.</p>
        </div>
        <span className="uc-actions">
          <Button variant="secondary" size="sm" icon={showing ? "eye-off" : "key"} onClick={() => setShowing((s) => !s)} aria-expanded={showing}>
            {showing ? "Hide code" : "Show code"}
          </Button>
          <Button variant="quiet" size="sm" onClick={() => setApp(true)}>
            Add to an app
          </Button>
          <Button variant="quiet" size="sm" disabled={busy} onClick={() => setReplacing(true)}>
            Replace
          </Button>
        </span>
      </div>

      {showing && (
        <div className="uc-live">
          <p className="uc-code num" aria-live="polite" aria-atomic="true">
            {code ? spaced(code.code) : "··· ···"}
          </p>
          {code && (
            <div className="uc-bar" aria-hidden="true">
              <i style={{ width: `${Math.round((left / code.period) * 100)}%` }} />
            </div>
          )}
          <p className="uc-note">{code ? `Changes in ${left}s` : "Reading…"}</p>
        </div>
      )}

      {status && (
        <p className="hint" data-error={status.crit} role="status">
          {status.msg}
        </p>
      )}

      <Modal open={app} onClose={() => setApp(false)} title="Add to an authenticator app" footer={<Button onClick={() => setApp(false)}>Done</Button>}>
        <div className="stack uc-app">
          <p className="dialog-lede">
            Scan this with any authenticator app (the one on your phone works). It then shows {name}'s unlock code
            whenever you need it, no sign-in needed.
          </p>
          {code ? <QrCode value={code.otpauth_url} size={208} label={`Unlock code setup for ${name}`} /> : <span className="wait" style={{ width: 208, height: 208 }} />}
          {code && <CopyField value={code.secret} label="Copy key" />}
          <p className="hint">Keep this to yourself: anyone with it can make unlock codes.</p>
        </div>
      </Modal>

      <Modal
        open={replacing}
        onClose={() => setReplacing(false)}
        title="Replace unlock code"
        danger
        footer={
          <>
            <Button variant="quiet" onClick={() => setReplacing(false)}>
              Cancel
            </Button>
            <Button variant="danger-solid" disabled={busy} onClick={() => void replace()}>
              Replace
            </Button>
          </>
        }
      >
        <p className="dialog-lede">
          Give {name} a new unlock code? The current one — and any authenticator app entry for it — stops working when
          the computer next checks in. Do this if someone may have seen the code or the QR.
        </p>
      </Modal>
    </div>
  );
}
