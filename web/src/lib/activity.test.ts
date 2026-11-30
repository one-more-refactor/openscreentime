import { expect, test } from "bun:test";
import { axisTop, hourSpan, summarize, weekday } from "./activity";

const day = (d: string, used_minutes: number) => ({ day: d, used_minutes, earned_minutes: 0, devices: [] });

test("the axis ends on a round amount at or above the tallest bar", () => {
  expect(axisTop(0)).toBe(30);
  expect(axisTop(61)).toBe(90);
  expect(axisTop(240)).toBe(240);
  expect(axisTop(5000)).toBe(1440);
});

test("the average is over days with use, and the busiest day is named", () => {
  const s = summarize([day("2026-11-22", 0), day("2026-11-23", 60), day("2026-11-24", 120)]);
  expect(s.total).toBe(180);
  expect(s.average).toBe(90);
  expect(s.busiest?.day).toBe("2026-11-24");
  expect(summarize([day("2026-11-22", 0)])).toEqual({ total: 0, average: null, busiest: null, daysUsed: 0 });
});

test("days and hours read the way a person says them", () => {
  expect(weekday("2026-11-23")).toBe("Mon");
  expect(hourSpan(9)).toBe("09:00–10:00");
  expect(hourSpan(23)).toBe("23:00–00:00");
});
