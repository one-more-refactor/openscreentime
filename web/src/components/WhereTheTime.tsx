// ============================================================================
// Where the time went — apps and sites, in minutes (`GET /api/usage/where`).
//
// Apps: what was open in their session ("running", not "in front") — a
// catalog app, or any app from the computer's app grid by its name there.
// Sites: the site their browser's history says they were on, by name only.
// Private windows leave no history, so they aren't in it.
//
// `UsageList` is the one bar list both use; the Activity tab uses it too.
// ============================================================================
import { useEffect, useState } from "react";
import * as api from "../api";
import type { Catalog, UsageEntry, WhereData } from "../types";
import { AppGlyph } from "./AppGlyph";
import { duration } from "../lib/format";

const minutes = (secs: number) => (secs < 60 ? "<1 min" : duration(secs / 60));

export const APPS_NOTE = "Apps count while they're open on their computers — not what was in front.";
export const SITES_NOTE = "Sites come from the browser's history, by name only. Private windows aren't in it.";

/** Rows of name · bar · time, biggest first. Bars share one scale (the biggest row). */
export function UsageList({ entries, name, limit = 8 }: { entries: UsageEntry[]; name?: (key: string) => string; limit?: number }) {
  const [all, setAll] = useState(false);
  const max = Math.max(...entries.map((a) => a.seconds), 1);
  const shown = all ? entries : entries.slice(0, limit);
  return (
    <>
      <ul className="wt-list">
        {shown.map((a) => {
          const label = name ? name(a.key) : a.key;
          return (
            <li key={a.key} className="wt-row">
              <AppGlyph id={a.key} name={label} size={26} />
              <span className="wt-name" title={label}>
                {label}
              </span>
              <span className="wt-bar">
                <span className="wt-bar-fill" style={{ width: `${(a.seconds / max) * 100}%` }} />
              </span>
              <span className="wt-amount num">{minutes(a.seconds)}</span>
            </li>
          );
        })}
      </ul>
      {entries.length > limit && (
        <button type="button" className="wt-more" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${entries.length}`}
        </button>
      )}
    </>
  );
}

/** Apps and sites side by side (stacked on a phone), each with its caveat. */
export function AppsAndSites({ data, catalog }: { data: WhereData; catalog: Catalog | null }) {
  const appName = (id: string) => catalog?.apps.find((a) => a.id === id)?.name ?? id;
  return (
    <div className="wt-cols">
      <div>
        <h3 className="wt-h">Apps</h3>
        {data.apps.length === 0 ? <p className="meta">No apps yet.</p> : <UsageList entries={data.apps} name={appName} />}
        <p className="wt-note">{APPS_NOTE}</p>
      </div>
      <div>
        <h3 className="wt-h">Sites</h3>
        {data.sites.length === 0 ? <p className="meta">No sites yet.</p> : <UsageList entries={data.sites} />}
        <p className="wt-note">{SITES_NOTE}</p>
      </div>
    </div>
  );
}

export function WhereTheTime({ accountId, catalog, refreshKey }: { accountId: string; catalog: Catalog | null; refreshKey?: number }) {
  const [data, setData] = useState<WhereData | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .getWhere(accountId)
      .then((d) => alive && (setData(d), setFailed(false)))
      .catch(() => alive && setFailed(true));
    return () => {
      alive = false;
    };
  }, [accountId, refreshKey]);

  return (
    <section className="section">
      <div className="section-head">
        <h2 className="h2">Where the time went</h2>
      </div>
      <div className="card card-pad wt">
        {data ? (
          <AppsAndSites data={data} catalog={catalog} />
        ) : failed ? (
          <p className="meta">Couldn't load where the time went. It'll try again in a moment.</p>
        ) : (
          <span className="wait" style={{ height: 48 }} aria-label="Loading" />
        )}
      </div>
    </section>
  );
}
