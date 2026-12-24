import { uiText } from "../../../../lib/i18n";
import type { ReactNode } from "react";
import { AlertCircle, Loader2 } from "lucide-react";
import type { GitRead } from "./useGitRead";

/** A section heading: an uppercase label, with room for a note at the right. */
export function SectionHead({ label, note }: { label: string; note?: ReactNode }) {
  return (
    <div className="flex items-center gap-2 mt-4 mb-1.5 first:mt-0">
      <span className="text-[10.5px] font-semibold uppercase tracking-wider text-text-muted">{label}</span>
      <span className="flex-1" />
      {note !== undefined && <span className="text-[11px] text-text-muted">{note}</span>}
    </div>
  );
}

/** The bordered box a list of rows sits in. */
export function Box({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <div className={`bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden ${className}`}>{children}</div>;
}

export type PillTone = "info" | "warn" | "ok" | "muted";

const PILL_CLASS: Record<PillTone, string> = {
  info: "bg-brand/15 text-brand",
  warn: "bg-warning/15 text-warning",
  ok: "bg-success/15 text-success",
  muted: "bg-bg-sidebar text-text-muted",
};

export function Pill({ tone, children, title }: { tone: PillTone; children: ReactNode; title?: string }) {
  return (
    <span title={title} className={`inline-flex items-center px-1.5 py-px rounded text-[10.5px] font-medium whitespace-nowrap ${PILL_CLASS[tone]}`}>
      {children}
    </span>
  );
}

/** A one-line error with an icon. */
export function ErrorLine({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 px-3 py-2 text-[12px] text-danger">
      <AlertCircle size={13} className="mt-0.5 shrink-0" aria-hidden="true" />
      <span className="break-words">{children}</span>
    </p>
  );
}

export function LoadingLine({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-center gap-2 px-3 py-6 justify-center text-[12px] text-text-muted">
      <Loader2 size={13} className="animate-spin" aria-hidden="true" />
      {children}
    </p>
  );
}

export function EmptyLine({ children }: { children: ReactNode }) {
  return <p className="px-3 py-4 text-[12px] text-text-muted">{children}</p>;
}

/**
 * A read's loading and error states around `children`, which draws the
 * value. A failed refresh keeps the last value and shows the error above
 * it. `what` names the read, as in "Could not read the branches".
 */
export function ReadView<T>({ read, what, children }: { read: GitRead<T | null>; what: string; children: (value: T) => ReactNode }) {
  if (read.status === "loading") return <LoadingLine>{uiText("Reading")} {what}</LoadingLine>;
  const value = read.status === "loaded" ? read.value : read.last;
  return (
    <>
      {read.status === "failed" && (
        <ErrorLine>
          {uiText("Could not read")} {what}: {read.error}
        </ErrorLine>
      )}
      {value === null ? read.status === "loaded" && <EmptyLine>{uiText("This folder is not in a git repository.")}</EmptyLine> : children(value)}
    </>
  );
}
