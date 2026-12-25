import { Layers, Lock, Plug, Trash2 } from "lucide-react";
import { UI2_PLAIN_PILL } from "../lib/ui2Classes";

/**
 * The profile or integration that provides an entry to a project. `name` is
 * null for an integration this computer cannot name.
 */
export type ItemProvider =
  | { kind: "profile"; name: string }
  | { kind: "integration"; name: string | null };

/** "profile base", "integration Linear", or "an integration" when it has no known name. */
function providerPhrase(by: ItemProvider): string {
  return by.name === null ? "an integration" : `${by.kind} ${by.name}`;
}

/** What the user does to `verb` ("remove" or "change") an entry `by` provides. */
function providerAdvice(by: ItemProvider, verb: "remove" | "change"): string {
  if (by.kind === "profile") return `Edit the profile to ${verb} it.`;
  return "Remove the integration from this project to remove it.";
}

/** Pill shown in a drawer header for a built-in item that ships with Automatic. */
export function BuiltInBadge({ label = "Built-in" }: { label?: string }) {
  return (
    <span className={`text-[10px] font-semibold text-text-muted tracking-wider uppercase px-2 py-1 rounded-full bg-brand/10 border border-brand/20 ui2:normal-case ui2:tracking-normal ${UI2_PLAIN_PILL}`}>
      {label}
    </span>
  );
}

/** Pill shown in a drawer header for an item that cannot currently be edited (e.g. installed from a remote source). */
export function ReadOnlyBadge({ label = "Read-only", tooltip }: { label?: string; tooltip?: string }) {
  return (
    <span
      className={`flex items-center gap-1 px-2 py-1 rounded text-[11px] text-text-muted bg-bg-sidebar border border-border-strong/40 ${UI2_PLAIN_PILL}`}
      title={tooltip}
    >
      <Lock size={10} />
      <span>{label}</span>
    </span>
  );
}

/** Lock icon shown in a table row's checkbox cell in place of a checkbox, for a row that cannot be selected or deleted. */
export function LockCell({ tooltip }: { tooltip: string }) {
  return (
    <span title={tooltip}>
      <Lock size={11} className="text-text-muted/60" />
    </span>
  );
}

/**
 * Disabled remove button for a row that cannot be removed. It takes the place
 * of the live remove button so locked and unlocked rows keep their columns
 * aligned. `padding` must match the live button in the same list.
 */
export function LockedRemoveButton({
  by,
  padding = "p-1.5",
}: {
  by?: ItemProvider;
  padding?: "p-1" | "p-1.5";
}) {
  const reason = by
    ? `Provided by ${providerPhrase(by)}. ${providerAdvice(by, "remove")}`
    : "This item is required and cannot be removed.";
  return (
    <button
      type="button"
      disabled
      className={`${padding} text-text-muted opacity-40 cursor-not-allowed rounded flex-shrink-0`}
      title={reason}
      aria-label={reason}
    >
      <Trash2 size={12} />
    </button>
  );
}

/**
 * In-row pill for an entry a profile or an integration provides to a project.
 * The provider owns the entry, so the row that renders this badge hides its
 * remove control.
 */
export function InheritedBadge({ by }: { by: ItemProvider }) {
  const Icon = by.kind === "profile" ? Layers : Plug;
  const kindLabel = by.kind === "profile" ? "Profile" : "Integration";
  return (
    <span
      className="inline-flex items-center gap-1 text-[10px] text-text-muted bg-bg-sidebar border border-border-strong/40 rounded px-1.5 py-0.5 whitespace-nowrap flex-shrink-0"
      title={`Provided by ${providerPhrase(by)}. ${providerAdvice(by, "change")}`}
    >
      <Icon size={10} className="shrink-0" />
      <span>{by.name === null ? kindLabel : `${kindLabel}: ${by.name}`}</span>
    </span>
  );
}
