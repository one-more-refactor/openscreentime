// The kid's page talks to one person, in friendly words, with only a kid
// token — and keeps its head when home can't be reached.
import { afterEach, describe, expect, test } from "bun:test";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import type { KidDay } from "../types";
import { Kid, friendly, kidSentence } from "./Kid";

const day: KidDay = {
  name: "Mia",
  avatar: null,
  used_minutes: 30,
  granted_minutes: 0,
  limit_minutes: 90,
  budget_left_minutes: 60,
  minutes_left: 60,
  allowed: true,
  reason: "limit",
  stop_at: "2026-11-22T17:00:00+01:00",
  resume_at: null,
  paused: false,
  override_until: null,
  utc_offset_secs: 3600,
  blocked: { sites: ["example.com"], apps: ["TikTok"], categories: [] },
  app_limits: [],
  pending_ask: null,
  last_answer: null,
};

const realFetch = globalThis.fetch;
afterEach(() => {
  cleanup();
  globalThis.fetch = realFetch;
  sessionStorage.clear();
  window.history.replaceState(null, "", "/");
});

describe("words", () => {
  test("time reads like a person says it", () => {
    expect(friendly(1)).toBe("1 minute");
    expect(friendly(45)).toBe("45 minutes");
    expect(friendly(60)).toBe("1 hour");
    expect(friendly(80)).toBe("1 hour and 20 minutes");
  });

  test("one sentence for every kind of day", () => {
    expect(kidSentence(day)).toBe("You have 1 hour left.");
    expect(kidSentence({ ...day, minutes_left: 10 })).toBe("Almost done — 10 minutes left.");
    expect(kidSentence({ ...day, allowed: false, minutes_left: 0 })).toBe("That's all for today. See you tomorrow!");
    expect(kidSentence({ ...day, paused: true })).toBe("Screens are paused for now.");
    expect(kidSentence({ ...day, limit_minutes: null, minutes_left: null })).toBe("No limit today. Enjoy!");
  });
});

describe("the page", () => {
  test("sends the token from the fragment as a Bearer, and drops it from the address bar", async () => {
    let auth = "";
    globalThis.fetch = (async (_url: string, init?: RequestInit) => {
      auth = (init?.headers as Record<string, string>).Authorization;
      return new Response(JSON.stringify(day), { status: 200 });
    }) as typeof fetch;
    window.history.replaceState(null, "", "/kid#t=kidtoken123");
    render(<Kid />);
    await waitFor(() => expect(screen.getByText("You have 1 hour left.")).toBeTruthy());
    expect(auth).toBe("Bearer kidtoken123");
    expect(window.location.hash).toBe("");
    expect(screen.getByText("TikTok")).toBeTruthy();
  });

  test("offline: says time still counts, never an error", async () => {
    globalThis.fetch = (async () => {
      throw new TypeError("Failed to fetch");
    }) as unknown as typeof fetch;
    window.history.replaceState(null, "", "/kid#t=kidtoken123");
    render(<Kid />);
    await waitFor(() => expect(screen.getByText(/your time is still counted on this computer/)).toBeTruthy());
  });
});
