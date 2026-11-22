// ============================================================================
// The family, fetched once (`GET /api/family`) and shared: the rail and the
// page subscribe to one store, so there is one fetch and one truth.
//
// While anyone watches it refreshes quietly — every 20 s, every 5 s while
// someone's screen stops within five minutes — so a new ask and "1 min left"
// → "Time's up" arrive without navigating. A hidden tab doesn't poll; a
// failed refresh keeps the last good snapshot on screen.
// ============================================================================
import { useEffect, useState } from "react";
import * as api from "../api";
import type { Ask, Device, FamilyChild, StopReason } from "../types";
import { stopIsNear } from "./day";

export type { FamilyChild } from "../types";

/** Minutes until their screen stops — the server's number, the computer's verdict. */
export function minutesLeft(c: FamilyChild): number | null {
  if (c.limit_minutes === null) return null;
  return Math.max(0, c.left_minutes ?? c.limit_minutes - c.used_minutes);
}

/** Why their screen is stopped right now, or null while it may be on. */
export function stoppedBy(c: FamilyChild): StopReason | null {
  if (c.paused) return "paused";
  return c.rules && !c.rules.allowed ? (c.rules.reason ?? "limit") : null;
}

/** What the ring fills toward: used + left, so ring and number agree. Null = no limit. */
export function ringTarget(used: number, left: number | null): number | null {
  return left === null ? null : used + left;
}

export interface FamilyState {
  devices: Device[] | null;
  children: FamilyChild[];
  requests: Ask[];
  error: string | null;
  loading: boolean;
}

const EMPTY: FamilyState = { devices: null, children: [], requests: [], error: null, loading: true };

let state: FamilyState = EMPTY;
const listeners = new Set<(s: FamilyState) => void>();
let inflight: Promise<void> | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;

/** How long until the next quiet refresh. */
export function pollDelay(children: FamilyChild[], now = Date.now()): number {
  return children.some((c) => !c.paused && stopIsNear(c.rules, now)) ? 5_000 : 20_000;
}

function emit(next: Partial<FamilyState>) {
  state = { ...state, ...next };
  for (const l of listeners) l(state);
}

async function load(): Promise<void> {
  if (inflight) return inflight;
  inflight = (async () => {
    try {
      const f = await api.getFamily();
      emit({ devices: f.devices, children: f.children, requests: f.requests, error: null, loading: false });
    } catch (e) {
      emit({ error: e instanceof Error ? e.message : "Couldn't load the family", loading: false });
    } finally {
      inflight = null;
      schedule();
    }
  })();
  return inflight;
}

const hidden = () => typeof document !== "undefined" && document.visibilityState === "hidden";

function schedule() {
  if (timer) clearTimeout(timer);
  timer = null;
  if (listeners.size === 0) return;
  timer = setTimeout(() => {
    timer = null;
    if (!hidden()) void load();
  }, pollDelay(state.children));
}

if (typeof document !== "undefined") {
  document.addEventListener("visibilitychange", () => {
    if (!hidden() && listeners.size > 0 && !inflight) void load();
  });
}

/** A change anywhere (a grant, a pause) refreshes every view at once. */
export function familyChanged(): void {
  void load();
}

/** Drop everything on sign-out. */
export function resetFamily(): void {
  if (timer) clearTimeout(timer);
  timer = null;
  state = EMPTY;
  inflight = null;
  for (const l of listeners) l(state);
}

export function useFamily(): FamilyState & { reload: () => Promise<void> } {
  const [local, setLocal] = useState<FamilyState>(state);
  useEffect(() => {
    listeners.add(setLocal);
    if (!state.devices && !inflight) void load();
    else {
      setLocal(state);
      if (!timer && !inflight) schedule();
    }
    return () => {
      listeners.delete(setLocal);
      if (listeners.size === 0 && timer) {
        clearTimeout(timer);
        timer = null;
      }
    };
  }, []);
  return { ...local, reload: load };
}
