-- The whole schema of one household. One server = one family; there is no
-- tenant column anywhere.
--
-- Times people read (created_at, last_seen, override_until, …) are RFC 3339
-- text. Expiry times the server compares in SQL are unix seconds (INTEGER),
-- so a comparison never depends on how a timestamp was formatted.

-- Parents: the only people who sign in to the console.
CREATE TABLE parents (
    id          TEXT PRIMARY KEY,           -- also the passkey's user handle
    name        TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

CREATE TABLE passkeys (
    id             TEXT PRIMARY KEY,
    parent_id      TEXT NOT NULL REFERENCES parents(id) ON DELETE CASCADE,
    credential_id  BLOB NOT NULL UNIQUE,
    passkey        TEXT NOT NULL,           -- webauthn-rs `Passkey`, JSON
    nickname       TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    last_used_at   TEXT
);

-- One-time recovery codes, shown once at registration. Only the sha256 is kept.
CREATE TABLE recovery_codes (
    code_hash  TEXT PRIMARY KEY,
    parent_id  TEXT NOT NULL REFERENCES parents(id) ON DELETE CASCADE,
    used_at    TEXT
);

-- Console sessions. The cookie holds the token; this table only its sha256.
CREATE TABLE sessions (
    token_hash  TEXT PRIMARY KEY,
    parent_id   TEXT NOT NULL REFERENCES parents(id) ON DELETE CASCADE,
    expires_at  INTEGER NOT NULL
);

-- "Invite the other parent" links. The row is deleted when it is used.
CREATE TABLE invites (
    token_hash  TEXT PRIMARY KEY,
    created_by  TEXT NOT NULL REFERENCES parents(id) ON DELETE CASCADE,
    expires_at  INTEGER NOT NULL
);

-- The kids. `rules` is the `rules::Rules` JSON document; `{}` = no limits.
CREATE TABLE people (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    avatar          TEXT,
    rules           TEXT NOT NULL DEFAULT '{}',
    paused          INTEGER NOT NULL DEFAULT 0,
    override_until  TEXT,
    created_at      TEXT NOT NULL
);

-- Paired computers. The agent's bearer token is stored hashed.
CREATE TABLE devices (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    hostname        TEXT NOT NULL,
    token_hash      TEXT NOT NULL UNIQUE,
    unlock_secret   TEXT NOT NULL,          -- TOTP, base32
    agent_version   TEXT NOT NULL DEFAULT '',
    utc_offset_min  INTEGER NOT NULL DEFAULT 0,
    last_seen       TEXT,
    created_at      TEXT NOT NULL
);

-- The OS logins on a computer, as the agent reports them, and whose they are.
-- The CHECK is the last line of the rule "an admin login is never managed":
-- the handlers refuse it first, the database refuses it anyway.
-- `kid_token` belongs to one login on one computer: the agent gets it on
-- every sync (and writes it for the kid's own app), so it is stored as is.
-- It works only while the login is managed, and only reads that person's day
-- and asks — the ask is then known to come from this computer.
CREATE TABLE logins (
    id         TEXT PRIMARY KEY,
    device_id  TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    uid        INTEGER NOT NULL,
    name       TEXT NOT NULL,
    full_name  TEXT NOT NULL DEFAULT '',
    admin      INTEGER NOT NULL,
    person_id  TEXT REFERENCES people(id) ON DELETE SET NULL,
    locked     INTEGER NOT NULL DEFAULT 0,
    kid_token  TEXT NOT NULL UNIQUE,
    UNIQUE (device_id, uid),
    CHECK (person_id IS NULL OR (admin = 0 AND uid >= 1000))
);

-- A computer waiting for a parent to claim it (15 minutes). `token` holds the
-- new device token only between the claim and the agent's next poll; the row
-- is deleted when the agent picks it up.
CREATE TABLE pairings (
    code         TEXT PRIMARY KEY,
    secret_hash  TEXT NOT NULL,
    hostname     TEXT NOT NULL,
    logins       TEXT NOT NULL,             -- JSON [Login], as the agent sent it
    expires_at   INTEGER NOT NULL,
    device_id    TEXT,
    token        TEXT
);

-- Screen time per login per day (the computer's own day): totals the agent
-- reports and the server replaces, never adds. `apps` = {catalog id: seconds}.
CREATE TABLE usage (
    device_id  TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    uid        INTEGER NOT NULL,
    day        TEXT NOT NULL,
    seconds    INTEGER NOT NULL,
    apps       TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (device_id, uid, day)
);

-- "More time" given to a person on a day: a parent's "+30" or an approved ask
-- (id = the ask's id). History only (the console's "earned today"): the time
-- itself is given by moving `people.override_until`, never as budget.
CREATE TABLE grants (
    id          TEXT PRIMARY KEY,
    person_id   TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    day         TEXT NOT NULL,
    minutes     INTEGER NOT NULL,
    source      TEXT NOT NULL,              -- parent | ask
    created_at  TEXT NOT NULL
);
CREATE INDEX grants_by_day ON grants (person_id, day);

-- Unlock codes typed on a computer, by the agent's id. A code is an
-- override (it must beat bedtime and allowed hours, which budget doesn't):
-- it moves `people.override_until` to at least `until`. The id makes a
-- re-sent sync apply it once.
CREATE TABLE code_unlocks (
    id          TEXT PRIMARY KEY,
    person_id   TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    until       TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

-- "Can I have more time?" from the kid page or the agent.
CREATE TABLE asks (
    id               TEXT PRIMARY KEY,
    person_id        TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    device_id        TEXT REFERENCES devices(id) ON DELETE SET NULL,
    minutes          INTEGER NOT NULL,
    note             TEXT NOT NULL DEFAULT '',
    status           TEXT NOT NULL DEFAULT 'pending',   -- pending | approved | denied
    granted_minutes  INTEGER,
    created_at       TEXT NOT NULL,
    decided_at       TEXT
);
