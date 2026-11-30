# API

Every route is in `server/src/router.rs`, grouped by who may call it. All
bodies are JSON. Errors are `{"error": {"code", "message"}}` with a matching
status. Any unknown path under `/api/` or `/agent/` is a JSON 404; every other
path is the console (`OST_WEB_DIR`, `index.html` fallback).

Who may call what:

| Caller | Proof | Routes |
|---|---|---|
| anyone | — | `/health`, `/api/catalog`, `/api/auth/config`, `/api/auth/logout`, `/install.sh`, `/download/{file}` |
| anyone, rate-limited | — | `/api/auth/register/*`, `/api/auth/login/*`, `/api/auth/recover` (30/min); `/agent/pair*`, `/api/pair/{code}` (90/min) |
| parent | cookie `ost_session` (HttpOnly, SameSite=Lax, Secure unless the public URL is `http://`) | every other `/api/*`, and `/api/pair/{code}` |
| kid | `Authorization: Bearer <kid_token>` | `GET /api/kid`, `POST /api/kid/ask` |
| computer | `Authorization: Bearer <device token>` | `POST /agent/sync` |

A bearer token is never a session: kid and device tokens get 401 on parent
routes. Console links: `#setup=TOKEN` (first run, as before),
`/invite/TOKEN`, `/pair/CODE`, `/approve/ID`, `/kid#t=TOKEN` (path routes; the kid token stays in the fragment).

## Sign-in (passkeys + recovery codes)

- `GET /api/auth/config` → `{needs_setup, setup_code_required}`.
- `POST /api/auth/register/start {name, setup_token?, invite?}` → WebAuthn
  creation options (`{publicKey}`). First run needs `setup_token`
  (`OST_BOOTSTRAP_TOKEN`, or the one the server logs at start); after that
  only an unused `invite` works (else `403 registration_closed` / `410`).
- `POST /api/auth/register/finish {credential}` → `{account, recovery_codes: [8]}`
  + session. The codes are shown this once.
- `POST /api/auth/login/start` → options (discoverable, no name);
  `POST /api/auth/login/finish {credential}` → `{account}` + session.
- `POST /api/auth/recover {code}` → `{account, recovery_codes_left, add_passkey: true}`
  + session; the code is spent (`401 wrong_code` the second time). The console
  then runs `/api/me/passkeys/new/*`.
- `POST /api/auth/logout` → 204.
- `GET /api/me` → `{account: {id, display_name, role: "parent", created_at}}`.
- `GET /api/me/passkeys` → `{passkeys: [{id, nickname, created_at, last_used_at}]}`;
  `POST /api/me/passkeys/new/start|finish`; `DELETE /api/me/passkeys/{id}`
  (409 for your last one).
- `GET /api/me/recovery-codes` → `{unused, total}`; `POST` → `{codes}` (new set).
- `POST /api/invites` → `{url, token, expires_at}` (one use, 3 days).

## Family and people

- `GET /api/family` → `{children, devices, requests, parents, server_time}`.
  A child: the Member fields below plus `key`, `account_id`, `name`,
  `used_minutes`, `earned_minutes` (more time given today — history, not budget), `limit_minutes` (null =
  none), `left_minutes`, `rules` (the verdict: `allowed, reason,
  minutes_left, stop_at, resume_at, budget_left_secs, override_until,
  utc_offset_secs`), `utc_offset_secs`, `locked`, `devices: [{id, name,
  status, locked}]`, `pending_requests`, `managed: true`.
- Member: `{id, display_name, avatar, policy: Rules, paused, override_until, created_at}`.
  `Rules` is `rules/src/lib.rs` exactly; `{}` = no limits.
- `GET /api/members` → `{members}`; `POST {display_name, avatar?}` → 201 `{member}`;
  `PATCH /api/members/{id} {display_name?, avatar?}`; `DELETE` → 204.
- `PUT /api/members/{id}/policy {policy: Rules}` → `{member}` (400 if
  `Rules::validate` refuses it).
- `POST /api/members/{id}/pause {paused}`, `…/override {until: RFC 3339 | null}`
  (≤ 7 days), `…/grant {minutes: 1–240}` → `{member}` (+ `granted_minutes_today`).
- **More time** (`…/grant`, an approved ask, an unlock code) always means
  *the next stop moves N minutes later*, whatever the stop is (limit,
  bedtime, allowed hours). The server evaluates the person's rules now (pause
  ignored, current override counted): base = the next stop if allowed, now if
  stopped; `override_until = max(override_until, base + N)`. If nothing stops
  them in the next 48 h, it is only recorded. It is never budget:
  `earned_minutes`/`granted_minutes` are history only.
- `GET /api/members/{id}/history?days=14` → `{days: [{day, used_minutes, earned_minutes, devices: [{id, name, used_minutes}]}]}`.
- `GET /api/usage/where?account_id=ID[&day=YYYY-MM-DD][&days=N]` → where the
  time went on `day` (default: today on the person's clock) or over the `N`
  days ending with it (1–60): `{day, from, seconds, apps: [{key, seconds}],
  sites: [{key, seconds}], hours: [24 × seconds], devices: [{id, name,
  seconds}]}`. An app's `key` is a catalog id or the app's own name; a
  site's is its host name. The 50 biggest of each.

## Computers

- Device: `{id, name, hostname, agent_version, status: online|offline, locked,
  last_seen, created_at, utc_offset_secs, users: [DeviceUser]}`.
  DeviceUser: `{id, device_id, uid, os_username, display_name, admin,
  manageable, account_id, locked, used_minutes_today}`.
- `GET /api/devices` → `{devices}`; `PATCH /api/devices/{id} {name}` →
  `{device}`; `DELETE` → 204 (its token dies at once).
- `POST /api/device-users/{id}/assign-account {account_id | null}` →
  `{device_user}`. **An admin login (or uid < 1000) is refused: `403 admin_login`.**
- `GET /api/devices/{id}/unlock-code` → `{code, seconds_left, period, device_name, secret, otpauth_url}`;
  `POST …/unlock-code/rotate` → the same with a new secret. TOTP, SHA-1, 30 s, 6 digits.

## Asks

- Ask: `{id, account_id, name, minutes, note, status: pending|approved|denied,
  granted_minutes, created_at, decided_at, device_id, device_name, approve_url}`.
- `GET /api/asks[?status=]` → `{requests}`; `GET /api/asks/{id}` → `{request}`.
- `POST /api/asks/{id}/approve {minutes?}` (default: as asked) / `…/deny` →
  `{request}`; 409 once answered. Approving is "more time" (below).

## Kid

A kid token belongs to one managed login on one computer (sync hands it
out per login). It stops working when that login is unassigned, and an ask
made with it records that computer (`device_id`, `device_name`).

- `GET /api/kid` → `{name, avatar, used_minutes, granted_minutes,
  limit_minutes, budget_left_minutes, minutes_left, allowed, reason, stop_at,
  resume_at, paused, override_until, utc_offset_secs, blocked: {sites, apps,
  categories}, app_limits: [{app, name, minutes}], pending_ask: {id, minutes,
  note, created_at, approve_url} | null, last_answer: {id, status, minutes,
  decided_at} | null}` (last answer = within 12 h).
- `POST /api/kid/ask {minutes: 1–240, note?}` → `{id, approve_url}`. One ask
  waits at a time; asking again returns the waiting one.

## Agent protocol

Exactly as in `docs/REWRITE.md`, plus:

- `POST /agent/pair {hostname, logins: [Login]}` → `{code, secret, url, expires_in_secs: 900}`.
- `GET /agent/pair/{code}` + `X-Pair-Secret` → `202 {status: "waiting"}`,
  `200 {device_id, token}` once (then 404), `401` wrong secret, `410` expired.
- `GET /api/pair/{code}` (parent) → `{code, hostname, logins: [{uid, name,
  full_name, admin, manageable}], claimed, expires_at}`;
  `POST /api/pair/{code} {name, logins: [{uid, person_id | null}]}` → 201
  `{device}`; 409 if claimed, 410 if expired, 403 `admin_login`.
- `POST /agent/sync` — the request is recorded first, then answered.
  **`granted_secs_today` is always 0** (kept for the wire format): more time
  arrives as `override_until` (RFC 3339 or null). A `code_grants` entry
  `{id, uid, minutes, at, until}` sets `override_until = max(override_until,
  min(until, now + minutes + 24 h))`, once per id; without `until` it is
  more time as above. The answer to that same request already carries it.
  Response `asks` = asks of the people managed here from the last 48 h (kid
  page or agent): `[{id, uid, status, minutes}]`, `minutes` = granted if
  approved. A usage row is `{uid, day, seconds, apps: {name: seconds},
  sites: {host: seconds}, hours: [24 × seconds]}` (`sites` and `hours` are
  optional: an older agent sends neither). Usage rows older than 60 days,
  app names that are empty, longer than 48 characters or hold control
  characters, sites that aren't plain host names, and ids that aren't
  `[A-Za-z0-9_-]{1,64}` are dropped. A removed computer gets 401.

## Installing the agent

`GET /install.sh` is `OST_AGENT_DIR/install.sh` if present, else the copy
built in from `deploy/install.sh`, with `@OST_SERVER@` replaced by
`OST_PUBLIC_URL`. So `(wget -qO- HOST/install.sh || curl -fsSL
HOST/install.sh) | sudo sh` needs no arguments: it refuses anything but
amd64, fetches `HOST/download/ost` (from `OST_AGENT_DIR`), installs it to
`/usr/local/bin/ost`, runs `ost install`, then `ost pair --server HOST`.

## Changes for the console (vs 0.6)

Kept as they were: `/api/auth/register/*` (body adds `invite`),
`/api/auth/login/*`, `/api/auth/logout`, `/api/me/passkeys*`, `/api/family`,
`/api/members` GET/POST/PATCH/DELETE, `/api/devices` GET/PATCH/DELETE,
`/api/devices/{id}/unlock-code[/rotate]`,
`/api/device-users/{id}/assign-account`, `/api/usage/where`, `/install.sh`.

Changed shapes:

- `register/finish`, `login/finish` return `{account}` (+ `recovery_codes`),
  not `{admin}`. `/api/me` is `{account}` only (no `household`, `admin`,
  `tenant`); `account.role` is always `"parent"`.
- `/api/auth/config`: no `auth` object (no OIDC).
- `/api/family`: no `profiles`; children lose `age_bracket`, `theme`,
  `effective_theme`, `profile_id`, `profile_name`, `goal_minutes`, `blocked`,
  `blocks`, `blocked_apps`, `can_ask`, `self_managed`; gain `policy`,
  `paused`, `override_until`; `devices[]` lose `lock_pending`,
  `device_user_id`. `requests` are Asks (above), not EarnRequests. Adds `parents`.
- Member (`/api/members*`): only the fields above (no email, role, bracket,
  birthdate, theme, profile_id); `POST` takes `{display_name, avatar?}`.
- Device: no `tenant_id, os, tamper_level, public_ip, lock_pending,
  last_state, offline_allowed_until, pending_commands, unsorted_logins,
  recovery_codes_unused, owner_account_id`; never `pending`. DeviceUser:
  no `profile_*`, `earned_minutes_today`, `unsorted`; adds `uid, admin,
  manageable, locked`. `PATCH` takes `{name}` only.
- `assign-account` accepts `null` (unmanage) and returns `{device_user}`.
- `unlock-code` adds `secret`, `otpauth_url`; rotate drops `recovery_codes_cleared`.
- `/api/usage/where`: no `sites_hidden_*`.
- `/api/catalog` is `rules/catalog.json` as is: apps carry `domains,
  processes, flatpaks` (no `has_native_client`); categories carry `domains`
  (no `app_ids` — derive from `app.category`).
- `/health` → `{status, version}` (no `service`, `db`).

Moved: `PUT /api/profiles/{id} {policy}` → `PUT /api/members/{id}/policy`;
`/api/device-users/{id}/credit-time` → `POST /api/members/{id}/grant`;
`/api/earn-requests*` → `/api/asks*`; device lock/unlock → person
`…/pause`; `/api/agent/download/{file}` → `/download/{file}`.

New: `/api/auth/recover`, `/api/me/recovery-codes`, `/api/invites`,
`/api/members/{id}/{pause,override,grant,history}`, `/api/asks/{id}`,
`/api/pair/{code}`, `/api/kid`, `/api/kid/ask`.

Gone: `/api/auth/code/*`, `/api/auth/voucher`, `/api/auth/link`,
`/api/auth/oidc/*`, `/api/auth/confirm*` (no 428 step-up anywhere),
`/api/me/telegram*`, `/api/me/{today,rules,where,history,ask,goal}`,
`POST /api/devices`, `/api/devices/{id}/{lock,unlock,ping,commands,users,
offline-window,enroll-token,vpn,recovery-codes}`,
`/api/device-users/{id}/{assign-profile,usage}`, `/api/profiles*`,
`/api/commands/*`, `/api/parent-tokens*`, `/api/parent/*`,
`/api/members/{id}/{block,unblock}`, `/api/events`, `/api/vpn-profiles/*`,
`/api/agent/latest`, and every old `/agent/*` route.
