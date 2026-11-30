// The arithmetic behind the Activity tab's charts: a round axis for minutes,
// day labels, and the summary numbers. Pure, so it is tested.
import type { HistoryDay } from "../types";

/** A round top for an axis of minutes — whole or half hours, never below 30 min. */
export function axisTop(maxMinutes: number): number {
  const steps = [30, 60, 90, 120, 180, 240, 300, 360, 480, 600, 720, 960, 1200, 1440];
  return steps.find((s) => s >= maxMinutes) ?? 1440;
}

/** "2026-11-24" as a date on the browser's calendar (no time-zone shift). */
export function dayDate(day: string): Date {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export const weekday = (day: string) => dayDate(day).toLocaleDateString("en", { weekday: "short" });
export const longDay = (day: string) => dayDate(day).toLocaleDateString("en", { weekday: "long", day: "numeric", month: "long" });
export const shortDay = (day: string) => dayDate(day).toLocaleDateString("en", { day: "numeric", month: "short" });

export interface Summary {
  total: number;
  /** per day with any use; null when there was none */
  average: number | null;
  busiest: HistoryDay | null;
  daysUsed: number;
}

export function summarize(days: HistoryDay[]): Summary {
  const used = days.filter((d) => d.used_minutes > 0);
  const total = days.reduce((sum, d) => sum + d.used_minutes, 0);
  const busiest = used.reduce<HistoryDay | null>((best, d) => (best && best.used_minutes >= d.used_minutes ? best : d), null);
  return { total, average: used.length ? total / used.length : null, busiest, daysUsed: used.length };
}

/** "14" → "14:00–15:00" */
export const hourSpan = (h: number) => `${String(h).padStart(2, "0")}:00–${String((h + 1) % 24).padStart(2, "0")}:00`;
