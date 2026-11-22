// SIGN IN — passkeys only. A fresh server shows "Create your household"
// (your name + the `#setup=` code → a passkey → your recovery codes once).
// "Lost your passkey?" signs in with a recovery code, then enrolls a new one.
// Calls: /api/auth/config, /api/auth/register/*, /api/auth/login/*, /api/auth/recover, /api/me/passkeys/new/*.
import { useEffect, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import * as api from "../api";
import type { AuthConfig } from "../types";
import { dismissed, useSession } from "../lib/session";
import { forgetSetupToken, setupToken } from "../lib/fragment";
import { sentence } from "../lib/format";
import { Wordmark } from "../components/Wordmark";
import { PasskeyButton } from "../components/PasskeyButton";
import { TextInput } from "../components/TextInput";
import { Button } from "../components/Button";
import { RecoveryCodes } from "../components/RecoveryCodes";

type Step = "doors" | "recover" | "enroll" | "codes";

/** The sign-in box every door page shares: the lockup, then one task. */
export function Door({ children, wide = false }: { children: ReactNode; wide?: boolean }) {
  return (
    <div className="signin">
      <div className={`signin-box${wide ? " signin-wide" : ""}`}>
        <Wordmark size={1.625} className="signin-lockup" />
        {children}
      </div>
    </div>
  );
}

export function Login() {
  const { refresh } = useSession();
  const navigate = useNavigate();
  const from = (useLocation().state as { from?: string } | null)?.from ?? "/";
  const [config, setConfig] = useState<AuthConfig | null>(null);
  const [step, setStep] = useState<Step>("doors");
  const [token, setToken] = useState(setupToken);
  const [name, setName] = useState("");
  const [code, setCode] = useState("");
  const [left, setLeft] = useState<number | null>(null);
  const [codes, setCodes] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .getAuthConfig()
      .then(setConfig)
      .catch(() => setConfig({ needs_setup: false, setup_code_required: false }));
  }, []);

  const fail = (e: unknown, fallback: string) =>
    setError(dismissed(e) ? null : e instanceof Error && e.message ? sentence(e.message) : fallback);

  async function done() {
    await refresh();
    navigate(from, { replace: true });
  }

  async function create() {
    if (!name.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      setCodes(await api.register(name.trim(), { setup_token: token }));
      forgetSetupToken();
      setStep("codes");
    } catch (e) {
      if (e instanceof api.ApiError && e.code === "registration_closed") setConfig({ needs_setup: false, setup_code_required: false });
      fail(e, "That didn't work. Try again.");
    } finally {
      setBusy(false);
    }
  }

  async function passkey() {
    setError(null);
    try {
      await api.signIn();
      await done();
    } catch (e) {
      fail(e, "That passkey didn't work. Try again.");
    }
  }

  async function recover() {
    if (!code.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      setLeft((await api.recover(code.trim())).recovery_codes_left);
      setStep("enroll");
    } catch (e) {
      fail(e, "That code didn't work.");
    } finally {
      setBusy(false);
    }
  }

  async function enroll() {
    setError(null);
    try {
      await api.addPasskey();
      await done();
    } catch (e) {
      fail(e, "The passkey wasn't added. Try again.");
    }
  }

  const err = error && (
    <p className="hint signin-error" data-error="true" role="alert">
      {error}
    </p>
  );

  if (!config) return <Door>{null}</Door>;

  if (step === "codes") {
    return (
      <Door>
        <h1 className="signin-title">Your recovery codes</h1>
        <RecoveryCodes codes={codes} onDone={() => void done()} />
      </Door>
    );
  }

  if (config.needs_setup) {
    return (
      <Door>
        <form
          className="signin-form"
          onSubmit={(e) => {
            e.preventDefault();
            void create();
          }}
        >
          <h1 className="signin-title">Create your household</h1>
          <p className="signin-sub">Your name, then a passkey on this device or your phone. No password, anywhere.</p>
          <TextInput label="Your name" autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Philip" autoFocus />
          {(!token || error) && (
            <TextInput
              label="Setup code"
              autoComplete="off"
              spellCheck={false}
              value={token}
              onChange={(e) => setToken(e.target.value.trim())}
              hint="It's in the link the server printed when it started."
            />
          )}
          <Button type="submit" block icon="passkey" disabled={!name.trim() || busy}>
            {busy ? "Waiting for your passkey…" : "Create passkey"}
          </Button>
        </form>
        {err}
      </Door>
    );
  }

  if (step === "recover") {
    return (
      <Door>
        <form
          className="signin-form"
          onSubmit={(e) => {
            e.preventDefault();
            void recover();
          }}
        >
          <h1 className="signin-title">Lost your passkey?</h1>
          <p className="signin-sub">Type one of the recovery codes you saved. Each works once.</p>
          <TextInput
            label="Recovery code"
            className="signin-code"
            autoComplete="one-time-code"
            autoCapitalize="characters"
            spellCheck={false}
            value={code}
            onChange={(e) => setCode(e.target.value)}
            placeholder="ABCD-EFGH-JKLM"
            autoFocus
          />
          <Button type="submit" block disabled={!code.trim() || busy}>
            {busy ? "Checking…" : "Continue"}
          </Button>
          <div className="signin-row">
            <Button size="sm" variant="quiet" onClick={() => setStep("doors")}>
              Back
            </Button>
          </div>
        </form>
        {err}
      </Door>
    );
  }

  if (step === "enroll") {
    return (
      <Door>
        <div className="signin-form">
          <h1 className="signin-title">You're in. Add a new passkey</h1>
          <p className="signin-sub">
            So next time is one tap again.
            {left !== null && ` You have ${left} recovery ${left === 1 ? "code" : "codes"} left — make a new set in Settings.`}
          </p>
          <PasskeyButton variant="primary" label="Add a passkey" onActivate={enroll} />
          <div className="signin-row">
            <Button size="sm" variant="quiet" onClick={() => void done()}>
              Not now
            </Button>
          </div>
        </div>
        {err}
      </Door>
    );
  }

  return (
    <Door>
      <div className="signin-form">
        <h1 className="signin-title">Sign in</h1>
        <p className="signin-sub">With the passkey on this device, or scan with your phone.</p>
        <PasskeyButton variant="primary" label="Sign in with a passkey" onActivate={passkey} />
        <p className="signin-foot">
          <button type="button" className="link" onClick={() => setStep("recover")}>
            Lost your passkey?
          </button>
        </p>
      </div>
      {err}
    </Door>
  );
}
