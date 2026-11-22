// "+N min" moves the next stop N minutes later (from now, if stopped) — the
// button says where that lands, on the computer's clock.
import { expect, test } from "bun:test";
import type { FamilyChild } from "../types";
import { moreTimeUntil } from "./PersonToday";

const now = Date.parse("2026-11-22T14:00:00Z");
const child = (rules: Partial<FamilyChild["rules"]>, paused = false) =>
  ({ paused, utc_offset_secs: 3600, rules: { allowed: true, stop_at: null, ...rules } }) as FamilyChild;

test("moves the next stop, read where the computer is", () => {
  expect(moreTimeUntil(child({ stop_at: "2026-11-22T15:10:00+01:00" }), 30, now)).toBe("15:40");
});
test("stopped: from now", () => {
  expect(moreTimeUntil(child({ allowed: false, stop_at: "2026-11-22T15:00:00+01:00" }), 15, now)).toBe("15:15");
});
test("nothing stops them soon, or paused: no promise", () => {
  expect(moreTimeUntil(child({}), 15, now)).toBeNull();
  expect(moreTimeUntil(child({ stop_at: "2026-11-22T15:10:00+01:00" }, true), 15, now)).toBeNull();
});
