// ============================================================================
// Where today went — the catalog apps that were running on their computers
// today, in minutes (`GET /api/usage/where`). "Running", not "in front": the
// agent counts an app while it's open in their session. Sites aren't counted
// (plain Debian has no DNS log to read them from).
// ============================================================================
import { useEffect, useState } from "react";
import * as api from "../api";
import type { Catalog, WhereData } from "../types";
import { AppGlyph } from "./AppGlyph";
import { duration } from "../lib/format";

const minutes = (secs: number) => (secs < 60 ? "<1 min" : duration(secs / 60));

export function WhereTheTime({ accountId, catalog, refreshKey }: { accountId: string; catalog: Catalog | null; refreshKey?: number }) {
  const [data, setData] = useState<WhereData | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .getWhere(accountId)
      .then((d) => alive && setData(d))
      .catch(() => alive && setFailed(true));
    return () => {
      alive = false;
    };
  }, [accountId, refreshKey]);

  if (failed) return null;
  const name = (id: string) => catalog?.apps.find((a) => a.id === id)?.name ?? id;
  const max = Math.max(...(data?.apps.map((a) => a.seconds) ?? []), 1);

  return (
    <section className="section">
      <div className="section-head">
        <h2 className="h2">Where the time went</h2>
      </div>
      <div className="card card-pad wt">
        {!data ? (
          <span className="wait" style={{ height: 48 }} aria-label="Loading" />
        ) : data.apps.length === 0 ? (
          <p className="meta">No apps from the list yet today.</p>
        ) : (
          <>
            <ul className="wt-list">
              {data.apps.slice(0, 8).map((a) => (
                <li key={a.key} className="wt-row">
                  <AppGlyph id={a.key} name={name(a.key)} size={26} />
                  <span className="wt-name">{name(a.key)}</span>
                  <span className="wt-bar">
                    <span className="wt-bar-fill" style={{ width: `${(a.seconds / max) * 100}%` }} />
                  </span>
                  <span className="wt-amount num">{minutes(a.seconds)}</span>
                </li>
              ))}
            </ul>
            <p className="wt-note">Apps count while they're open on their computers — not what was in front.</p>
          </>
        )}
      </div>
    </section>
  );
}
