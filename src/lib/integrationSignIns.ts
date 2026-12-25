/**
 * The sign-ins that wait for the browser, and what came of them.
 *
 * They live here and not in a screen, because the user can close a drawer or
 * change page while the browser is open. The waiting state, Cancel and the
 * result are then still there on return.
 */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Integration, IntegrationConnection } from "./integrations";

/** How an account is being connected. `renew` signs in again to one that exists. */
export type SignInMethod = "sign_in" | "existing_server" | "renew";

/** One attempt that has not ended. */
export interface RunningSignIn {
  /** What it signs in to: see {@link connectTarget} and {@link renewTarget}. One attempt runs per target. */
  target: string;
  integrationId: string;
  method: SignInMethod;
  label: string;
  /** The MCP server the user picked, for `existing_server`. */
  server: string;
  cancelling: boolean;
}

/** What the user should know about an attempt that ended. It stays until dismissed or tried again. */
export interface SignInNotice {
  id: number;
  target: string;
  integrationId: string;
  tone: "error" | "info";
  message: string;
}

export interface SignIns {
  running: readonly RunningSignIn[];
  notices: readonly SignInNotice[];
}

type Outcome = { connection: IntegrationConnection | null; warning: string | null } | { error: unknown };

/** The reply to a command that adds an account. `warning` is the reason a step after that failed. */
interface AddedAccount {
  connection: IntegrationConnection;
  warning: string | null;
}

/** The working state of an attempt, which screens do not see. */
interface Attempt {
  id: string;
  target: string;
  integrationId: string;
  integrationName: string;
  accountName: string;
  method: SignInMethod;
  outcome: Outcome | null;
  cancelling: boolean;
  /** The engine confirmed the cancel, so a later outcome is not wanted. */
  cancelled: boolean;
  /** The account a cancel already dealt with. */
  handledConnection: string | null;
}

const attempts = new Map<string, Attempt>();
const subscribers = new Set<() => void>();
const settledListeners = new Set<() => void | Promise<void>>();
let state: SignIns = { running: [], notices: [] };
let lastNotice = 0;

function publish(next: Partial<SignIns>): void {
  state = { ...state, ...next };
  subscribers.forEach((notify) => notify());
}

function subscribe(notify: () => void): () => void {
  subscribers.add(notify);
  return () => subscribers.delete(notify);
}

/** The running sign-ins and the results to show. */
export function useSignIns(): SignIns {
  return useSyncExternalStore(subscribe, () => state);
}

/** The target of connecting a new account. */
export const connectTarget = (integrationId: string): string => `connect:${integrationId}`;
/** The target of signing in again to an account. */
export const renewTarget = (connectionId: string): string => `renew:${connectionId}`;

/**
 * Calls `listener` when an attempt has ended, before it leaves `running`. The
 * attempt waits for it, so a screen that reads its list here does not flash
 * the state from before. Returns the function that removes the listener.
 */
export function onSignInSettled(listener: () => void | Promise<void>): () => void {
  settledListeners.add(listener);
  return () => settledListeners.delete(listener);
}

export function dismissSignInNotice(id: number): void {
  publish({ notices: state.notices.filter((notice) => notice.id !== id) });
}

/** Forgets every attempt and result. For tests, which share this module. */
export function resetSignIns(): void {
  attempts.clear();
  publish({ running: [], notices: [] });
}

function withoutNotices(target: string): SignInNotice[] {
  return state.notices.filter((notice) => notice.target !== target);
}

/** Shows `message` in place of anything said before about the same target. */
function report(attempt: Attempt, tone: SignInNotice["tone"], message: string): void {
  const { target, integrationId } = attempt;
  publish({ notices: [...withoutNotices(target), { id: ++lastNotice, target, integrationId, tone, message }] });
}

/** Lets the screens read again, then takes the attempt off the list. */
async function settle(attempt: Attempt): Promise<void> {
  await Promise.allSettled([...settledListeners].map(async (listener) => listener()));
  if (attempts.get(attempt.target) !== attempt) return;
  attempts.delete(attempt.target);
  publish({ running: state.running.filter((running) => running.target !== attempt.target) });
}

/** An id only this attempt has. `crypto.randomUUID` is missing where the page is not a secure context. */
function newAttemptId(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function failureText(attempt: Attempt, error: unknown): string {
  return attempt.method === "renew"
    ? `The ${attempt.accountName} account could not be signed in: ${error}`
    : `Your ${attempt.integrationName} account could not be connected: ${error}`;
}

/** Reports an attempt nobody cancelled. */
function reportOutcome(attempt: Attempt, outcome: Outcome): void {
  if ("error" in outcome) report(attempt, "error", failureText(attempt, outcome.error));
  else if (outcome.warning) {
    const added =
      attempt.method === "existing_server"
        ? `Your MCP server is now used as a ${attempt.integrationName} account`
        : `Your ${attempt.integrationName} account was added`;
    report(attempt, "error", `${added}, but a later step failed: ${outcome.warning}`);
  }
}

/** Removes the account a cancelled attempt had already added. */
async function removeUnwanted(attempt: Attempt, connectionId: string): Promise<void> {
  if (attempt.handledConnection === connectionId) return;
  attempt.handledConnection = connectionId;
  try {
    await invoke("disconnect_integration", { connectionId });
    report(attempt, "info", `The ${attempt.integrationName} sign-in was cancelled, and the account it had added was removed.`);
  } catch (err: unknown) {
    report(
      attempt,
      "error",
      `The ${attempt.integrationName} sign-in finished before it was cancelled, and the account could not be removed: ${err}. ` +
        "The account is still connected. You can disconnect it in Library > Integrations.",
    );
  }
}

async function start(
  attempt: Attempt,
  server: string,
  command: () => Promise<Extract<Outcome, { connection: unknown }>>,
): Promise<IntegrationConnection | null> {
  const { target, integrationId, method, accountName } = attempt;
  if (attempts.has(target)) return null;
  attempts.set(target, attempt);
  publish({
    running: [...state.running, { target, integrationId, method, label: accountName, server, cancelling: false }],
    notices: withoutNotices(target),
  });

  const outcome: Outcome = await command().catch((error: unknown) => ({ error }));
  attempt.outcome = outcome;
  if (attempt.cancelled) {
    // The engine said nothing was stored, so an account here is a surprise.
    if (method !== "renew" && "connection" in outcome && outcome.connection) {
      await removeUnwanted(attempt, outcome.connection.id);
      await settle(attempt);
    }
    return null;
  }
  // The cancel in progress decides what to say.
  if (attempt.cancelling) return null;
  reportOutcome(attempt, outcome);
  await settle(attempt);
  return "connection" in outcome ? outcome.connection : null;
}

function newAttempt(item: Integration, method: SignInMethod, target: string, accountName: string): Attempt {
  return {
    id: newAttemptId(),
    target,
    integrationId: item.id,
    integrationName: item.name,
    accountName,
    method,
    outcome: null,
    cancelling: false,
    cancelled: false,
    handledConnection: null,
  };
}

/** Connects a new account in the browser. Resolves to the account, or null when none was added. */
export function connectAccount(item: Integration, label: string): Promise<IntegrationConnection | null> {
  const attempt = newAttempt(item, "sign_in", connectTarget(item.id), label);
  return start(attempt, "", () =>
    invoke<AddedAccount>("connect_integration", {
      id: item.id,
      label,
      attemptId: attempt.id,
    }),
  );
}

/** Connects a new account through an MCP server the user already has. It cannot be cancelled. */
export function adoptServer(item: Integration, server: string, label: string): Promise<IntegrationConnection | null> {
  return start(newAttempt(item, "existing_server", connectTarget(item.id), label), server, () =>
    invoke<AddedAccount>("adopt_integration_server", { id: item.id, server, label }),
  );
}

/** Signs in again to an account that exists. */
export async function renewSignIn(item: Integration, account: IntegrationConnection): Promise<void> {
  const attempt = newAttempt(item, "renew", renewTarget(account.id), account.label);
  await start(attempt, "", async () => {
    await invoke("sign_in_integration", { connectionId: account.id, attemptId: attempt.id });
    return { connection: null, warning: null };
  });
}

function setCancelling(attempt: Attempt, cancelling: boolean): void {
  attempt.cancelling = cancelling;
  publish({
    running: state.running.map((running) => (running.target === attempt.target ? { ...running, cancelling } : running)),
  });
}

/**
 * Stops the attempt on `target`. It says that no account was added only once
 * the engine has confirmed it. An account that was stored first is removed.
 */
export async function cancelSignIn(target: string): Promise<void> {
  const attempt = attempts.get(target);
  if (!attempt || attempt.cancelling || attempt.method === "existing_server") return;
  setCancelling(attempt, true);
  let recorded: string | null;
  try {
    const reply = await invoke<{ recorded_connection_id: string | null }>("cancel_integration_sign_in", {
      attemptId: attempt.id,
    });
    recorded = reply.recorded_connection_id;
  } catch (err: unknown) {
    setCancelling(attempt, false);
    if (attempt.outcome === null) {
      report(attempt, "error", `The ${attempt.integrationName} sign-in could not be cancelled: ${err}`);
      return;
    }
    // The attempt ended by itself while the cancel failed.
    reportOutcome(attempt, attempt.outcome);
    await settle(attempt);
    return;
  }
  attempt.cancelled = true;
  const outcome = attempt.outcome;
  const finished = outcome !== null && "connection" in outcome;
  if (attempt.method === "renew") {
    if (recorded !== null || finished) {
      report(attempt, "info", `The sign-in had already finished, so the ${attempt.accountName} account is signed in.`);
    }
  } else {
    // The engine forgets an attempt that has ended, so its reply can be null
    // although the attempt added an account.
    const added = recorded ?? (finished ? outcome.connection?.id : null) ?? null;
    if (added !== null) await removeUnwanted(attempt, added);
    else report(attempt, "info", `The ${attempt.integrationName} sign-in was cancelled. No account was added.`);
  }
  await settle(attempt);
}
