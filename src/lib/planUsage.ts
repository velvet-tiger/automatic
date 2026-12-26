/**
 * What Tools > Usage knows of each plan, kept until the app quits, so
 * opening the page again shows it at once and does not ask every CLI again.
 */
import {
  planUsage,
  REPORTS_USAGE,
  type AgentAccount,
  type AgentAction,
  type AgentChoice,
  type AgentId,
  type AgentSetup,
  type PlanUsage,
  type UsageLimit,
} from "./agentSessions";

/** How long a reading is reused before opening the page asks again. */
export const READING_MAX_AGE_MS = 5 * 60_000;

/** A plan's usage, the account it is of when known, and when it was read, in milliseconds. */
export interface PlanReading {
  usage: PlanUsage;
  account: AgentAccount | null;
  at: number;
}

/** What is known of one plan. */
export interface PlanMemory {
  /** The last setup check. Null before the first one. */
  setup: AgentSetup | null;
  /** The last successful reading. */
  reading: PlanReading | null;
  /** Why the last check or read failed. Null when it did not. */
  error: string | null;
  /** Whether a new reading was asked for and has not come yet, however recent the last one is. */
  due: boolean;
}

const NOTHING: PlanMemory = { setup: null, reading: null, error: null, due: false };
const memories = new Map<string, PlanMemory>();
/** The reads running now, each with the account its plan was signed in to. */
const inFlight = new Map<string, { account: AgentAccount | null; done: Promise<void> }>();
let knownChoices: AgentChoice[] | null = null;

/** The key of an agent on one plan. */
export function planKey({ agent, plan }: { agent: AgentId; plan: string | null }): string {
  return `${agent}:${plan ?? ""}`;
}

/** What is known of the plan `choice` names. */
export function recall(choice: { agent: AgentId; plan: string | null }): PlanMemory {
  return memories.get(planKey(choice)) ?? NOTHING;
}

/** Change part of what is known of a plan. */
export function remember(choice: { agent: AgentId; plan: string | null }, change: Partial<PlanMemory>): void {
  memories.set(planKey(choice), { ...recall(choice), ...change });
}

/** The plans the page last listed, or null. */
export function lastChoices(): AgentChoice[] | null {
  return knownChoices;
}

export function rememberChoices(choices: AgentChoice[]): void {
  knownChoices = choices;
}

/** Whether two accounts differ. The same email can hold a plan in more than one organisation. */
function differs(a: AgentAccount | null, b: AgentAccount): boolean {
  return a === null || a.email !== b.email || a.organisation !== b.organisation || a.plan !== b.plan;
}

/**
 * Keep `setup`, a new check of its plan. What was read before is dropped
 * when it can be of another account: the plan is signed out or on an API
 * key now, or the check names another account. A CLI that did not answer
 * says nothing about the account, so the reading stays.
 */
export function rememberSetup(setup: AgentSetup): void {
  const { account } = setup;
  const gone = setup.state === "signedOut" || setup.state === "apiKey";
  const { reading } = recall(setup);
  const running = inFlight.get(planKey(setup));
  const keep = !gone && (reading === null || account === null || !differs(reading.account, account));
  if (running !== undefined && (gone || (account !== null && differs(running.account, account)))) inFlight.delete(planKey(setup));
  // A failure is of an earlier read. A plan that can be read is read again.
  remember(setup, keep ? { setup } : { setup, reading: null, error: null });
}

/** Ask for a new reading of the plan `choice` names. It stays asked for until one lands, on this visit or a later one. */
export function askAgain(choice: { agent: AgentId; plan: string | null }): void {
  remember(choice, { due: true });
}

/** Ask for a new reading of every plan known. */
export function askAllAgain(): void {
  for (const [key, memory] of memories) memories.set(key, { ...memory, due: true });
}

/** Whether a plan must be read: a new reading was asked for, or there is no recent one, or the last try failed. */
export function needsReading({ reading, error, due }: PlanMemory, now: number = Date.now()): boolean {
  return due || error !== null || reading === null || now - reading.at >= READING_MAX_AGE_MS;
}

/**
 * Ask the CLI how much of `setup`'s plan is used, and keep the answer or
 * why there is none. Joins a read already running. Never rejects.
 */
export function readPlan(setup: AgentSetup): Promise<void> {
  const key = planKey(setup);
  const running = inFlight.get(key);
  if (running !== undefined) return running.done;
  // An answer that is no longer wanted can be of the account before.
  const land = (change: Partial<PlanMemory>) => {
    if (inFlight.get(key)?.done !== done) return;
    inFlight.delete(key);
    remember(setup, { ...change, due: false });
  };
  const done: Promise<void> = planUsage(setup.agent, setup.plan).then(
    (usage) => land({ reading: { usage, account: usage.account ?? setup.account, at: Date.now() }, error: null }),
    (e: unknown) => land({ error: String(e) }),
  );
  inFlight.set(key, { account: setup.account, done });
  return done;
}

/** Drop the reading of the plan `choice` names, because its account may have changed in a way no check shows. */
export function forgetReading(choice: { agent: AgentId; plan: string | null }): void {
  inFlight.delete(planKey(choice));
  remember(choice, { reading: null, error: null });
}

/** Drop everything kept. For tests. */
export function forgetPlanUsage(): void {
  knownChoices = null;
  memories.clear();
  inFlight.clear();
}

/** Whether the CLI is asked about `setup`'s plan. An API key and a CLI that is not ready have no plan to read. */
export function canReadPlan(setup: AgentSetup): boolean {
  return setup.state === "ready";
}

/** The command that makes `setup`'s plan readable, or null when no command does. */
export function fixAction(setup: AgentSetup): AgentAction | null {
  return setup.state === "signedOut" || setup.state === "tooOld" ? (setup.actions[0] ?? null) : null;
}

/**
 * Why the plan could not be checked last time, or null. A CLI that is not
 * ready is one reason. An error is newer than the setup kept with it.
 */
export function problemOf({ setup, reading, error }: PlanMemory): string | null {
  if (error !== null) return error;
  if (setup !== null && reading !== null && !canReadPlan(setup)) return setup.message ?? `${setup.label} is not ready`;
  return null;
}

/** Why there are no limits to show, in a sentence, or null when there are some, or they are still to come. */
export function noLimitsReason({ setup, reading }: PlanMemory): string | null {
  if (setup === null) return null;
  // With no command to sign in, the setup's own words say what is wrong.
  if (setup.state === "signedOut" && fixAction(setup) !== null) return "Signed out. Sign in to see this plan's usage.";
  if (!canReadPlan(setup) && setup.state !== "apiKey" && reading === null) {
    const reasons = [setup.message ?? `${setup.label} is not ready, so its usage cannot be read.`, setup.actionsProblem];
    // Both hold the same words when the plan's folder is missing.
    return [...new Set(reasons.filter(Boolean))].join(" ");
  }
  if (!REPORTS_USAGE[setup.agent]) return `${setup.label} does not report plan limits.`;
  if (setup.state === "apiKey") return "Signed in with an API key. It is billed per token, so it has no plan limits.";
  if (reading !== null && reading.usage.limits.length === 0) return `${setup.label} reports no limits for this plan.`;
  return null;
}

/**
 * The plan and email, such as "Max (20x) · you@example.com". Figures are
 * always named after the account they were read for.
 */
export function accountLine({ setup, reading }: PlanMemory): string {
  const account = reading !== null ? reading.account : (setup?.account ?? null);
  return [account?.plan ?? reading?.usage.plan, account?.email].filter(Boolean).join(" · ");
}

/** Whether `limit`'s window ended after it was read, so its percent is out of date. */
export function hasReset(limit: UsageLimit, now: Date): boolean {
  return limit.resetsAt !== null && limit.resetsAt * 1000 <= now.getTime();
}
