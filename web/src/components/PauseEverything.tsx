// ============================================================================
// PAUSE EVERYTHING — the one control that stops every screen in the house.
//
// Two deliberate decisions:
//
// 1. **Hold, don't tap.** Pausing the whole house mid-sentence is not an
//    action to fire on a stray click. A bar fills along the card while you
//    hold, for 600 ms, and only then commits — long enough to mean it, short
//    enough to never feel like a chore. Releasing early cancels, visibly.
//    (A bar, not a ring: the ring only ever means time used today.)
//    Resuming is a plain tap: undoing a pause needs no ceremony.
//
// 2. **It reports what actually happened**, and can be undone from the note.
//    A pause reaches each computer on its next sync (within 15 seconds).
// ============================================================================
import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "../api";
import { useToast } from "../lib/toast";
import { Icon } from "./Icon";

/** How long the hold must last before the pause commits. */
const HOLD_MS = 600;

interface Props {
  /** Everyone it pauses (person ids). */
  people: string[];
  allPaused: boolean;
  /** Drives the calm settle across the family grid. */
  onSweep: (sweeping: boolean) => void;
  onDone: () => void | Promise<void>;
}

type Phase = "idle" | "holding" | "working";

export function PauseEverything({ people, allPaused, onSweep, onDone }: Props) {
  const { toast } = useToast();
  const [phase, setPhase] = useState<Phase>("idle");
  const [progress, setProgress] = useState(0);
  const raf = useRef(0);
  const startedAt = useRef(0);
  const committed = useRef(false);
  const runRef = useRef<(pause: boolean) => Promise<void>>(async () => {});

  const cancelHold = useCallback(() => {
    cancelAnimationFrame(raf.current);
    committed.current = false;
    setProgress(0);
    setPhase((p) => (p === "holding" ? "idle" : p));
  }, []);

  useEffect(() => () => cancelAnimationFrame(raf.current), []);

  const run = useCallback(
    async (pause: boolean) => {
      setPhase("working");
      if (pause) onSweep(true);
      try {
        const results = await Promise.allSettled(people.map((id) => api.pause(id, pause)));
        const failed = results.filter((r) => r.status === "rejected").length;
        const undo = { label: "Undo", run: () => runRef.current(!pause) };
        if (failed === results.length) {
          toast(pause ? "Couldn't pause anyone. Try again." : "Couldn't resume. Try again.", "crit");
        } else if (failed > 0) {
          toast(`${results.length - failed} of ${results.length} ${pause ? "paused" : "resumed"} — ${failed} failed.`, "warn");
        } else {
          toast(pause ? "Every screen is paused." : "Everyone is back on.", "ok", undo);
        }
        await onDone();
      } finally {
        setTimeout(() => onSweep(false), 520);
        setProgress(0);
        setPhase("idle");
      }
    },
    [people, onDone, onSweep, toast],
  );
  runRef.current = run;

  function beginHold() {
    if (phase === "working") return;
    // Resuming is a plain tap — only the pausing direction is held.
    if (allPaused) {
      void run(false);
      return;
    }
    committed.current = false;
    startedAt.current = performance.now();
    setPhase("holding");
    const tick = (now: number) => {
      const t = Math.min(1, (now - startedAt.current) / HOLD_MS);
      setProgress(t);
      if (t >= 1) {
        committed.current = true;
        void run(true);
        return;
      }
      raf.current = requestAnimationFrame(tick);
    };
    raf.current = requestAnimationFrame(tick);
  }

  function endHold() {
    if (committed.current) return;
    cancelHold();
  }

  const busy = phase === "working";
  const label = allPaused
    ? busy
      ? "Resuming…"
      : "Resume everything"
    : busy
      ? "Pausing…"
      : "Pause everything";
  const hint = allPaused
    ? "Every screen in the house is paused. Tap to resume."
    : phase === "holding"
      ? "Keep holding…"
      : `Stops everyone's screens at once. Press and hold to pause.`;

  return (
    <div className="pause card" data-paused={allPaused} data-phase={phase}>
      <button
        type="button"
        className="pause-btn"
        data-phase={phase}
        aria-label={label}
        aria-pressed={allPaused}
        disabled={busy}
        onPointerDown={beginHold}
        onPointerUp={endHold}
        onPointerLeave={endHold}
        onPointerCancel={endHold}
        // Keyboard: space/enter can't express a hold, so they commit directly.
        // Requiring a held key would make the control unusable without a mouse.
        onKeyDown={(e) => {
          if ((e.key === " " || e.key === "Enter") && !e.repeat && !busy) {
            e.preventDefault();
            void run(!allPaused);
          }
        }}
      >
        <Icon name={allPaused ? "play" : "pause"} size={22} />
      </button>
      <div className="pause-copy">
        <p className="pause-label">{label}</p>
        <p className="pause-hint">{hint}</p>
      </div>
      <span className="pause-hold" style={{ transform: `scaleX(${progress})` }} aria-hidden="true" />
    </div>
  );
}
