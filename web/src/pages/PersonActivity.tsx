// A PERSON, OVER TIME — the Activity tab (/child/:key/activity): a bar per day
// for the last 7, 14 or 30 days, then where that time went: the hours of the
// day, apps, sites and computers. Pick a bar to look at that one day.
// Calls: GET /api/members/{id}/history, GET /api/usage/where, GET /api/catalog.
//
// One series, one colour (the brand green: time). The picked day keeps its
// colour and the others step back; the dashed line is today's daily limit.
import { useEffect, useState } from "react";
import * as api from "../api";
import type { Catalog, HistoryDay, WhereData } from "../types";
import { axisTop, hourSpan, longDay, shortDay, summarize, weekday } from "../lib/activity";
import { duration } from "../lib/format";
import { AppsAndSites, UsageList } from "../components/WhereTheTime";
import type { PersonCtx } from "./Person";

const RANGES = [7, 14, 30];

function DaysChart({ days, limit, picked, onPick }: { days: HistoryDay[]; limit: number | null; picked: string | null; onPick: (day: string | null) => void }) {
  const top = axisTop(Math.max(...days.map((d) => d.used_minutes), limit ?? 0));
  const today = days[days.length - 1]?.day;
  // A label under every bar for a week; under Mondays (and today) beyond that.
  const labelled = (d: HistoryDay) => days.length <= 7 || d.day === today || weekday(d.day) === "Mon";
  return (
    <div className="ac-chart" data-dense={days.length > 14}>
      <div className="ac-axis" aria-hidden>
        <span>{duration(top)}</span>
        <span>{duration(top / 2)}</span>
        <span>0</span>
      </div>
      <div className="ac-plot">
        <span className="ac-grid" style={{ bottom: "100%" }} />
        <span className="ac-grid" style={{ bottom: "50%" }} />
        {limit !== null && limit <= top && (
          <span className="ac-limit" style={{ bottom: `${(limit / top) * 100}%` }}>
            <span>Limit {duration(limit)}</span>
          </span>
        )}
        <div className="ac-bars" role="group" aria-label="Screen time per day">
          {days.map((d) => (
            <button
              key={d.day}
              type="button"
              className="ac-col"
              aria-pressed={picked === d.day}
              data-dim={picked !== null && picked !== d.day}
              aria-label={`${longDay(d.day)}: ${duration(d.used_minutes)}`}
              onClick={() => onPick(picked === d.day ? null : d.day)}
            >
              <span className="ac-tip" role="presentation">
                <b className="num">{duration(d.used_minutes)}</b>
                {d.day === today ? "Today" : `${weekday(d.day)} ${shortDay(d.day)}`}
              </span>
              <span className="ac-bar" style={{ height: `${(d.used_minutes / top) * 100}%` }} data-empty={d.used_minutes === 0} />
              <span className="ac-x">{labelled(d) ? (d.day === today ? "Today" : days.length <= 7 ? weekday(d.day) : shortDay(d.day)) : ""}</span>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

/** The 24 hours of the day; `days` > 1 shows the average per day. */
function HoursChart({ hours, days }: { hours: number[]; days: number }) {
  const mins = hours.map((s) => s / 60 / days);
  const top = Math.max(...mins, 1);
  return (
    <div className="ac-hours">
      <div className="ac-hbars" role="group" aria-label="Screen time by hour of the day">
        {mins.map((m, h) => (
          <span key={h} className="ac-hcol" tabIndex={m > 0 ? 0 : -1} aria-label={`${hourSpan(h)}: ${duration(m)}`}>
            <span className="ac-tip" role="presentation">
              <b className="num">{m > 0 && m < 1 ? "<1 min" : duration(m)}</b>
              {hourSpan(h)}
            </span>
            <span className="ac-bar" style={{ height: `${(m / top) * 100}%` }} data-empty={m === 0} />
          </span>
        ))}
      </div>
      <div className="ac-hx" aria-hidden>
        {["00:00", "06:00", "12:00", "18:00", "24:00"].map((t) => (
          <span key={t}>{t}</span>
        ))}
      </div>
    </div>
  );
}

export function PersonActivity({ ctx }: { ctx: PersonCtx }) {
  const { child } = ctx;
  const [range, setRange] = useState(7);
  const [picked, setPicked] = useState<string | null>(null);
  const [days, setDays] = useState<HistoryDay[] | null>(null);
  const [where, setWhere] = useState<WhereData | null>(null);
  const [failed, setFailed] = useState(false);
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  useEffect(() => {
    api.getCatalog().then(setCatalog, () => setCatalog(null));
  }, []);

  // `used_minutes` ticks up while they're on: refresh with it.
  useEffect(() => {
    let alive = true;
    api.getHistory(child.id, range).then(
      (d) => alive && (setDays(d), setFailed(false)),
      () => alive && setFailed(true),
    );
    return () => {
      alive = false;
    };
  }, [child.id, range, child.used_minutes]);

  useEffect(() => {
    let alive = true;
    const ask = picked ? api.getWhere(child.id, picked) : api.getWhere(child.id, undefined, range);
    ask.then(
      (d) => alive && setWhere(d),
      () => alive && setWhere(null),
    );
    return () => {
      alive = false;
    };
  }, [child.id, range, picked, child.used_minutes]);

  if (!days) {
    return failed ? (
      <div className="banner" role="status">
        <p className="banner-main">Couldn't load {child.name}'s activity. Check the connection and open this tab again.</p>
      </div>
    ) : (
      <span className="wait" style={{ height: 280 }} aria-label="Loading" />
    );
  }

  const sum = summarize(days);
  const one = picked ? days.find((d) => d.day === picked) : null;
  const scope = one ? longDay(one.day) : `The last ${range} days`;
  const hasHours = where ? where.hours.some((s) => s > 0) : false;

  return (
    <>
      <section className="card card-pad ac" aria-label="Screen time per day">
        <div className="ac-head">
          <div className="ac-tiles">
            <div className="ac-tile">
              <span className="label">{one ? "That day" : "In total"}</span>
              <span className="ac-num num">{duration(one ? one.used_minutes : sum.total)}</span>
            </div>
            <div className="ac-tile">
              <span className="label">A day, on average</span>
              <span className="ac-num num">{sum.average === null ? "–" : duration(sum.average)}</span>
              <span className="meta">{sum.daysUsed === 0 ? "no screen time yet" : `over ${sum.daysUsed} ${sum.daysUsed === 1 ? "day" : "days"} with screen time`}</span>
            </div>
            <div className="ac-tile">
              <span className="label">Longest day</span>
              <span className="ac-num num">{sum.busiest ? duration(sum.busiest.used_minutes) : "–"}</span>
              {sum.busiest && <span className="meta">{longDay(sum.busiest.day)}</span>}
            </div>
          </div>
          <div className="pills" role="group" aria-label="How far back">
            {RANGES.map((n) => (
              <button
                key={n}
                type="button"
                className="pill"
                data-on={range === n}
                aria-pressed={range === n}
                onClick={() => {
                  setRange(n);
                  setPicked(null);
                }}
              >
                {n} days
              </button>
            ))}
          </div>
        </div>
        <DaysChart days={days} limit={child.limit_minutes} picked={picked} onPick={setPicked} />
        <p className="wt-note">
          {picked ? (
            <button type="button" className="wt-more" onClick={() => setPicked(null)}>
              Back to all {range} days
            </button>
          ) : (
            "Pick a day to see where its time went."
          )}
        </p>
      </section>

      <section className="section">
        <div className="section-head">
          <h2 className="h2">Where the time went</h2>
          <span className="meta">{scope}</span>
        </div>
        {!where ? (
          <span className="wait" style={{ height: 160 }} aria-label="Loading" />
        ) : where.seconds === 0 ? (
          <div className="card card-pad">
            <p className="meta">No screen time {one ? "that day" : "in these days"}.</p>
          </div>
        ) : (
          <div className="ac-stack">
            <div className="card card-pad">
              <h3 className="wt-h">{one ? "When" : "When, on an average day"}</h3>
              {hasHours ? (
                <HoursChart hours={where.hours} days={one ? 1 : Math.max(sum.daysUsed, 1)} />
              ) : (
                <p className="meta">The hours show up once the computer's Screen Time is up to date (run the install line on it again).</p>
              )}
            </div>
            <div className="card card-pad wt">
              <AppsAndSites data={where} catalog={catalog} />
            </div>
            {where.devices.length > 1 && (
              <div className="card card-pad">
                <h3 className="wt-h">Computers</h3>
                <UsageList entries={where.devices.map((d) => ({ key: d.name, seconds: d.seconds }))} />
              </div>
            )}
          </div>
        )}
      </section>
    </>
  );
}
