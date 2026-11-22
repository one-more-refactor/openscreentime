// INVITE — a second parent joins: their name, a passkey of their own, then
// their recovery codes once. The link works once, for three days.
// Calls: POST /api/auth/register/start {name, invite}, /api/auth/register/finish.
import { useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import * as api from "../api";
import { dismissed, useSession } from "../lib/session";
import { sentence } from "../lib/format";
import { Button } from "../components/Button";
import { TextInput } from "../components/TextInput";
import { RecoveryCodes } from "../components/RecoveryCodes";
import { Door } from "./Login";

export function Invite() {
  const { token = "" } = useParams();
  const { refresh } = useSession();
  const navigate = useNavigate();
  const [name, setName] = useState("");
  const [codes, setCodes] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function join() {
    if (!name.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      setCodes(await api.register(name.trim(), { invite: token }));
    } catch (e) {
      setError(dismissed(e) ? null : e instanceof Error ? sentence(e.message) : "That didn't work. Try again.");
    } finally {
      setBusy(false);
    }
  }

  if (codes) {
    return (
      <Door>
        <h1 className="signin-title">Your recovery codes</h1>
        <RecoveryCodes codes={codes} onDone={() => void refresh().then(() => navigate("/", { replace: true }))} />
      </Door>
    );
  }

  return (
    <Door>
      <form
        className="signin-form"
        onSubmit={(e) => {
          e.preventDefault();
          void join();
        }}
      >
        <h1 className="signin-title">Join your family</h1>
        <p className="signin-sub">You were invited to look after the family's screen time. Your name, then a passkey.</p>
        <TextInput label="Your name" autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        <Button type="submit" block icon="passkey" disabled={!name.trim() || busy}>
          {busy ? "Waiting for your passkey…" : "Create passkey"}
        </Button>
      </form>
      {error && (
        <p className="hint signin-error" data-error="true" role="alert">
          {error}
        </p>
      )}
    </Door>
  );
}
