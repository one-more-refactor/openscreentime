// The shapes the server sends (docs/API.md). `Rules` mirrors
// rules/src/lib.rs exactly; everything else is what the console reads.

// ---- The rules document (rules/src/lib.rs) ---------------------------------

/** An allowed-hours window: on these weekdays (0 = Sunday), start to end. */
export interface Window {
  days: number[];
  /** "HH:MM" */
  start: string;
  /** "HH:MM"; "00:00" is midnight at the end of the day */
  end: string;
}

export interface Bedtime {
  start: string;
  end: string;
}

/** One person's rules. Every field has a default on the server; `{}` = no limits. */
export interface Rules {
  /** 0 = no daily limit */
  daily_limit_minutes: number;
  allowed_hours: Window[];
  bedtime: Bedtime | null;
  blocked_sites: string[];
  blocked_categories: string[];
  blocked_apps: string[];
  /** catalog app id → minutes a day */
  app_limits: Record<string, number>;
}

/** A partial document from the server, filled with the defaults. */
export function fullRules(r: Partial<Rules> | null | undefined): Rules {
  return {
    daily_limit_minutes: r?.daily_limit_minutes ?? 0,
    allowed_hours: r?.allowed_hours ?? [],
    bedtime: r?.bedtime ?? null,
    blocked_sites: r?.blocked_sites ?? [],
    blocked_categories: r?.blocked_categories ?? [],
    blocked_apps: r?.blocked_apps ?? [],
    app_limits: r?.app_limits ?? {},
  };
}

// ---- The catalog (rules/catalog.json, as is) -------------------------------

export interface CatalogApp {
  id: string;
  name: string;
  category: string;
  domains: string[];
  processes: string[];
  flatpaks: string[];
}

export interface CatalogCategory {
  id: string;
  name: string;
  blurb: string;
  domains: string[];
}

export interface Catalog {
  apps: CatalogApp[];
  categories: CatalogCategory[];
}

// ---- Sign-in ---------------------------------------------------------------

export interface Account {
  id: string;
  display_name: string;
  role: "parent";
  created_at: string;
}

export interface AuthConfig {
  needs_setup: boolean;
  setup_code_required: boolean;
}

export interface Passkey {
  id: string;
  nickname: string;
  created_at: string;
  last_used_at: string | null;
}

// ---- Family and people -----------------------------------------------------

export type StopReason = "limit" | "bedtime" | "outside_hours" | "paused";

/** The rules verdict, on the computer's clock (times carry its offset). */
export interface RulesVerdict {
  allowed: boolean;
  reason: StopReason | null;
  minutes_left: number | null;
  stop_at: string | null;
  resume_at: string | null;
  budget_left_secs: number | null;
  override_until: string | null;
  utc_offset_secs: number;
}

export interface Member {
  id: string;
  display_name: string;
  avatar: string | null;
  policy: Partial<Rules>;
  paused: boolean;
  override_until: string | null;
  created_at: string;
}

/** A person on the home screen: the Member plus their day. */
export interface FamilyChild extends Member {
  key: string;
  account_id: string;
  name: string;
  used_minutes: number;
  /** more time given today — history, not budget (it moves the next stop) */
  earned_minutes: number;
  /** null = no daily limit */
  limit_minutes: number | null;
  /** null = nothing stops them within two days */
  left_minutes: number | null;
  rules: RulesVerdict;
  utc_offset_secs: number;
  locked: boolean;
  devices: { id: string; name: string; status: "online" | "offline"; locked: boolean }[];
  pending_requests: number;
}

export interface Ask {
  id: string;
  account_id: string;
  name: string | null;
  minutes: number;
  note: string;
  status: "pending" | "approved" | "denied";
  granted_minutes: number | null;
  created_at: string;
  decided_at: string | null;
  device_id: string | null;
  device_name: string | null;
  approve_url: string;
}

export interface FamilyResponse {
  children: FamilyChild[];
  devices: Device[];
  requests: Ask[];
  parents: { id: string; display_name: string }[];
  server_time: string;
}

export interface UsageEntry {
  key: string;
  seconds: number;
}

/** Where the time went on `day`, or over the days `from`…`day`. */
export interface WhereData {
  day: string;
  from: string;
  seconds: number;
  /** key = a catalog app id, or the app's own name */
  apps: UsageEntry[];
  /** key = the site's name, e.g. "youtube.com" */
  sites: UsageEntry[];
  /** seconds in each hour of the day, 0–23 (all 0 from an old agent) */
  hours: number[];
  devices: { id: string; name: string; seconds: number }[];
}

export interface HistoryDay {
  day: string;
  used_minutes: number;
  earned_minutes: number;
  devices: { id: string; name: string; used_minutes: number }[];
}

// ---- Computers -------------------------------------------------------------

export interface DeviceUser {
  id: string;
  device_id: string;
  uid: number;
  os_username: string;
  display_name: string;
  admin: boolean;
  manageable: boolean;
  account_id: string | null;
  locked: boolean;
  used_minutes_today: number;
}

export interface Device {
  id: string;
  name: string;
  hostname: string;
  agent_version: string;
  status: "online" | "offline";
  locked: boolean;
  last_seen: string | null;
  created_at: string;
  utc_offset_secs: number;
  users: DeviceUser[];
}

export interface UnlockCode {
  code: string;
  seconds_left: number;
  period: number;
  device_name: string;
  secret: string;
  otpauth_url: string;
}

/** What the pair page shows: a computer waiting to be claimed. */
export interface Pairing {
  code: string;
  hostname: string;
  logins: { uid: number; name: string; full_name: string; admin: boolean; manageable: boolean }[];
  claimed: boolean;
  expires_at: string;
}

// ---- The kid's own page ----------------------------------------------------

export interface KidDay {
  name: string;
  avatar: string | null;
  used_minutes: number;
  granted_minutes: number;
  limit_minutes: number | null;
  budget_left_minutes: number | null;
  minutes_left: number | null;
  allowed: boolean;
  reason: StopReason | null;
  stop_at: string | null;
  resume_at: string | null;
  paused: boolean;
  override_until: string | null;
  utc_offset_secs: number;
  blocked: { sites: string[]; apps: string[]; categories: string[] };
  app_limits: { app: string; name: string; minutes: number }[];
  pending_ask: { id: string; minutes: number; note: string; created_at: string; approve_url: string } | null;
  last_answer: { id: string; status: "approved" | "denied"; minutes: number; decided_at: string } | null;
}
