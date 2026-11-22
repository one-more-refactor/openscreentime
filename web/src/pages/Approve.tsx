// APPROVE — "Mia asks for 30 more minutes": one big yes (with how many
// minutes) or no, made for a phone that just scanned the kid's QR code.
// Calls: GET /api/asks/{id}, POST /api/asks/{id}/approve {minutes} | /deny.
import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import * as api from "../api";
import type { Ask } from "../types";
import { ago, duration, sentence } from "../lib/format";
import { familyChanged } from "../lib/family";
import { Button, buttonClass } from "../components/Button";
import { Icon } from "../components/Icon";
import { Door } from "./Login";

export function Approve() {
  const { id = "" } = useParams();
  const [ask, setAsk] = useState<Ask | null>(null);
  const [minutes, setMinutes] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .getAsk(id)
      .then((a) => {
        setAsk(a);
        setMinutes(a.minutes);
      })
      .catch((e) => setError(e instanceof api.ApiError && e.status === 404 ? "That ask isn't there any more." : "Couldn't load the ask."));
  }, [id]);

  async function answer(yes: boolean) {
    setBusy(true);
    setError(null);
    try {
      setAsk(await api.answerAsk(id, yes, minutes));
      familyChanged();
    } catch (e) {
      setError(e instanceof Error ? sentence(e.message) : "That didn't go through. Try again.");
      // Answered elsewhere meanwhile: show how.
      if (e instanceof api.ApiError && e.status === 409) void api.getAsk(id).then(setAsk);
    } finally {
      setBusy(false);
    }
  }

  const who = ask?.name ?? "They";
  const choices = ask ? [...new Set([ask.minutes, 15, 30, 60])].sort((a, b) => a - b) : [];

  return (
    <Door>
      {!ask ? (
        <p className="signin-sub">{error ?? "Loading…"}</p>
      ) : ask.status === "pending" ? (
        <div className="signin-form approve">
          <h1 className="signin-title">
            {who} asks for {duration(ask.minutes)} more
          </h1>
          <p className="signin-sub">
            {ask.device_name ? `On ${ask.device_name} · ` : ""}
            <span className="num">{ago(ask.created_at)}</span>
          </p>
          {ask.note && <p className="approve-note">“{ask.note}”</p>}
          <div className="pills approve-minutes" role="radiogroup" aria-label="How many minutes">
            {choices.map((m) => (
              <button key={m} type="button" role="radio" aria-checked={minutes === m} className="pill" data-on={minutes === m} onClick={() => setMinutes(m)}>
                {duration(m)}
              </button>
            ))}
          </div>
          <Button size="lg" block icon="give-time" disabled={busy} onClick={() => void answer(true)}>
            Yes, give {duration(minutes)}
          </Button>
          <Button size="lg" block variant="secondary" disabled={busy} onClick={() => void answer(false)}>
            Not now
          </Button>
          {error && (
            <p className="hint" data-error="true" role="alert">
              {error}
            </p>
          )}
        </div>
      ) : (
        <div className="signin-form approve">
          <span className="approve-done" data-yes={ask.status === "approved"}>
            <Icon name={ask.status === "approved" ? "check" : "close"} size={28} />
          </span>
          <h1 className="signin-title">
            {ask.status === "approved" ? `${who} got ${duration(ask.granted_minutes ?? ask.minutes)} more` : `You told ${who} not now`}
          </h1>
          <p className="signin-sub">
            {ask.status === "approved" ? "It reaches their computer within 15 seconds." : "Their computer shows the answer."}
          </p>
          <Link to="/" className={buttonClass("secondary", "md", true)}>
            Back to the family
          </Link>
        </div>
      )}
    </Door>
  );
}
