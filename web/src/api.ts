// ============================================================================
// The console's one way to the server (docs/API.md). Parent calls ride the
// session cookie; the kid page sends its kid token as a Bearer instead.
// Errors are `{error: {code, message}}` → ApiError.
// ============================================================================
import {
  startAuthentication,
  startRegistration,
  type PublicKeyCredentialCreationOptionsJSON,
  type PublicKeyCredentialRequestOptionsJSON,
} from "@simplewebauthn/browser";
import type {
  Account,
  Ask,
  AuthConfig,
  Catalog,
  Device,
  DeviceUser,
  FamilyResponse,
  HistoryDay,
  KidDay,
  Member,
  Pairing,
  Passkey,
  Rules,
  UnlockCode,
  WhereData,
} from "./types";

export class ApiError extends Error {
  constructor(
    public code: string,
    message: string,
    public status: number,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

async function request<T>(path: string, init: RequestInit & { json?: unknown } = {}): Promise<T> {
  const { json, headers, ...rest } = init;
  const res = await fetch(path, {
    credentials: "include",
    ...rest,
    ...(json !== undefined ? { body: JSON.stringify(json) } : {}),
    headers: { "Content-Type": "application/json", ...(headers ?? {}) },
  });
  if (!res.ok) {
    let code = "http_error";
    let message = `${res.status} ${res.statusText}`;
    try {
      const body = (await res.json()) as { error?: { code?: string; message?: string } };
      code = body.error?.code ?? code;
      message = body.error?.message ?? message;
    } catch {
      /* not JSON */
    }
    throw new ApiError(code, message, res.status);
  }
  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

const post = <T>(path: string, json: unknown = {}) => request<T>(path, { method: "POST", json });

// ---- Sign-in: passkeys, recovery codes, invites ------------------------------
// webauthn-rs wraps its options as `{publicKey}`; @simplewebauthn wants the inside.

type Creation = { publicKey: PublicKeyCredentialCreationOptionsJSON };
type Request = { publicKey: PublicKeyCredentialRequestOptionsJSON };

export const getAuthConfig = () => request<AuthConfig>("/api/auth/config");
export const getMe = () => request<{ account: Account }>("/api/me");

/** A new parent: the first one (`setup_token`) or an invited one (`invite`).
 * Returns the recovery codes, shown this once. */
export async function register(name: string, door: { setup_token?: string; invite?: string }): Promise<string[]> {
  const opts = await post<Creation>("/api/auth/register/start", { name, ...door });
  const credential = await startRegistration({ optionsJSON: opts.publicKey });
  const done = await post<{ recovery_codes: string[] }>("/api/auth/register/finish", { credential });
  return done.recovery_codes;
}

export async function signIn(): Promise<void> {
  const opts = await post<Request>("/api/auth/login/start");
  const credential = await startAuthentication({ optionsJSON: opts.publicKey });
  await post("/api/auth/login/finish", { credential });
}

/** One recovery code → a session; the console then asks for a new passkey. */
export const recover = (code: string) =>
  post<{ account: Account; recovery_codes_left: number }>("/api/auth/recover", { code });

export const logout = () => post<void>("/api/auth/logout");

export async function listPasskeys(): Promise<Passkey[]> {
  return (await request<{ passkeys: Passkey[] }>("/api/me/passkeys")).passkeys;
}

export async function addPasskey(): Promise<void> {
  const opts = await post<Creation>("/api/me/passkeys/new/start");
  const credential = await startRegistration({ optionsJSON: opts.publicKey });
  await post("/api/me/passkeys/new/finish", { credential });
}

export const deletePasskey = (id: string) => request<void>(`/api/me/passkeys/${id}`, { method: "DELETE" });
export const recoveryCodesStatus = () => request<{ unused: number; total: number }>("/api/me/recovery-codes");
export const newRecoveryCodes = async () => (await post<{ codes: string[] }>("/api/me/recovery-codes")).codes;
export const createInvite = () => post<{ url: string; token: string; expires_at: string }>("/api/invites");

// ---- Family and people -------------------------------------------------------

export const getFamily = () => request<FamilyResponse>("/api/family");
let catalog: Promise<Catalog> | null = null;
/** The app and category catalog — fixed per server build, so fetched once. */
export function getCatalog(): Promise<Catalog> {
  catalog ??= request<Catalog>("/api/catalog").catch((e) => {
    catalog = null;
    throw e;
  });
  return catalog;
}

export async function listMembers(): Promise<Member[]> {
  return (await request<{ members: Member[] }>("/api/members")).members;
}

export async function createMember(display_name: string, avatar?: string): Promise<Member> {
  return (await post<{ member: Member }>("/api/members", { display_name, avatar })).member;
}

export const updateMember = (id: string, patch: { display_name?: string; avatar?: string }) =>
  request<{ member: Member }>(`/api/members/${id}`, { method: "PATCH", json: patch });
export const deleteMember = (id: string) => request<void>(`/api/members/${id}`, { method: "DELETE" });
export const setRules = (id: string, policy: Rules) =>
  request<{ member: Member }>(`/api/members/${id}/policy`, { method: "PUT", json: { policy } });
export const pause = (id: string, paused: boolean) => post(`/api/members/${id}/pause`, { paused });
/** "Unlocked until …": beats the limit, bedtime and hours. null ends it. */
export const setOverride = (id: string, until: string | null) => post(`/api/members/${id}/override`, { until });
export const grant = (id: string, minutes: number) => post(`/api/members/${id}/grant`, { minutes });
/** Where the time went: today, one `day`, or the `days` days ending with it. */
export const getWhere = (id: string, day?: string, days?: number) =>
  request<WhereData>(`/api/usage/where?account_id=${encodeURIComponent(id)}${day ? `&day=${day}` : ""}${days ? `&days=${days}` : ""}`);
/** One entry per day, oldest first, ending today on the person's clock. */
export async function getHistory(id: string, days: number): Promise<HistoryDay[]> {
  return (await request<{ days: HistoryDay[] }>(`/api/members/${id}/history?days=${days}`)).days;
}

// ---- Asks ----------------------------------------------------------------------

export async function getAsk(id: string): Promise<Ask> {
  return (await request<{ request: Ask }>(`/api/asks/${encodeURIComponent(id)}`)).request;
}
export async function answerAsk(id: string, yes: boolean, minutes?: number): Promise<Ask> {
  const path = `/api/asks/${encodeURIComponent(id)}/${yes ? "approve" : "deny"}`;
  return (await post<{ request: Ask }>(path, yes && minutes ? { minutes } : {})).request;
}

// ---- Computers -------------------------------------------------------------------

export async function listDevices(): Promise<Device[]> {
  return (await request<{ devices: Device[] }>("/api/devices")).devices;
}
export const renameDevice = (id: string, name: string) =>
  request<{ device: Device }>(`/api/devices/${id}`, { method: "PATCH", json: { name } });
export const deleteDevice = (id: string) => request<void>(`/api/devices/${id}`, { method: "DELETE" });
/** Point a login at a person, or null for "not managed". Admins: 403 admin_login. */
export const assignLogin = (loginId: string, account_id: string | null) =>
  post<{ device_user: DeviceUser }>(`/api/device-users/${loginId}/assign-account`, { account_id });
export const getUnlockCode = (id: string) => request<UnlockCode>(`/api/devices/${id}/unlock-code`);
export const rotateUnlockCode = (id: string) => post<UnlockCode>(`/api/devices/${id}/unlock-code/rotate`);

export const getPairing = (code: string) => request<Pairing>(`/api/pair/${encodeURIComponent(code)}`);
export const claimPairing = (code: string, name: string, logins: { uid: number; person_id: string | null }[]) =>
  post<{ device: Device }>(`/api/pair/${encodeURIComponent(code)}`, { name, logins });

// ---- The kid's page (Bearer kid token, never the cookie) ------------------------

const kidInit = (token: string) => ({ credentials: "omit" as const, headers: { Authorization: `Bearer ${token}` } });
export const getKid = (token: string) => request<KidDay>("/api/kid", kidInit(token));
export const kidAsk = (token: string, minutes: number, note: string) =>
  request<{ id: string; approve_url: string }>("/api/kid/ask", { method: "POST", json: { minutes, note }, ...kidInit(token) });
