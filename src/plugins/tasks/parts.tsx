/** Small pieces the task screens share. */

import type { ReactNode } from "react";
import {
  Circle,
  CircleCheck,
  CircleDashed,
  CircleDot,
  CircleX,
  Minus,
  SignalHigh,
  SignalLow,
  SignalMedium,
  Siren,
  type LucideIcon,
} from "lucide-react";
import { UI2_BOX, UI2_BUTTON, UI2_PRIMARY_BUTTON, UI2_ROW_BUTTON } from "../../lib/ui2Classes";
import { PRIORITY_LABEL } from "./logic";
import type { TaskPriority, TaskStatus, TaskStatusKind } from "./types";

export const SECTION_LABEL =
  "text-[11px] font-semibold uppercase tracking-wide text-text-muted ui2:normal-case ui2:tracking-normal ui2:text-[12px]";
export const BOX = `bg-bg-input border border-border-strong/40 rounded-lg ${UI2_BOX}`;
export const BUTTON = `inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] border border-border-strong/40 text-text-base hover:bg-surface-hover disabled:opacity-40 whitespace-nowrap ${UI2_BUTTON}`;
export const PRIMARY_BUTTON = `inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40 whitespace-nowrap ${UI2_PRIMARY_BUTTON}`;
/** A button inside a row. */
export const SMALL_BUTTON = `inline-flex shrink-0 items-center gap-1 px-2 py-0.5 rounded-[5px] text-[11px] border border-border-strong/40 bg-bg-input text-text-base hover:bg-surface-hover disabled:opacity-40 whitespace-nowrap ${UI2_ROW_BUTTON}`;
export const ICON_BUTTON =
  "p-1.5 rounded-md text-text-muted hover:text-text-base hover:bg-surface-hover disabled:opacity-40 disabled:hover:bg-transparent";
/** A row of the list or the table, open or not. */
export const ROW_ON = "bg-bg-sidebar ui2:bg-selected";
export const ROW_OFF = "hover:bg-bg-sidebar/60 ui2:hover:bg-hovered";

/** By the kind and never the name, because teams rename statuses. */
const STATUS_LOOK: Readonly<Record<TaskStatusKind, { icon: LucideIcon; tone: string }>> = {
  backlog: { icon: CircleDashed, tone: "text-text-muted" },
  to_do: { icon: Circle, tone: "text-text-muted" },
  started: { icon: CircleDot, tone: "text-warning" },
  done: { icon: CircleCheck, tone: "text-brand" },
  canceled: { icon: CircleX, tone: "text-text-muted" },
};

export function StatusIcon({ status, label }: { status: TaskStatus; label?: string }) {
  const { icon: Icon, tone } = STATUS_LOOK[status.kind];
  return <Icon size={13} className={`shrink-0 ${tone}`} aria-label={label} aria-hidden={label === undefined} />;
}

const PRIORITY_LOOK: Readonly<Record<TaskPriority, { icon: LucideIcon; tone: string }>> = {
  urgent: { icon: Siren, tone: "text-danger" },
  high: { icon: SignalHigh, tone: "text-text-base" },
  medium: { icon: SignalMedium, tone: "text-text-muted" },
  low: { icon: SignalLow, tone: "text-text-muted" },
  none: { icon: Minus, tone: "text-text-muted" },
};

/** `named` gives the icon a name of its own, for a place that shows no text beside it. */
export function PriorityIcon({ priority, named = false }: { priority: TaskPriority; named?: boolean }) {
  const { icon: Icon, tone } = PRIORITY_LOOK[priority];
  const name = priority === "none" ? PRIORITY_LABEL.none : `${PRIORITY_LABEL[priority]} priority`;
  return (
    <span title={name} className="shrink-0">
      <Icon size={13} className={tone} aria-label={named ? name : undefined} aria-hidden={!named} />
    </span>
  );
}

/** One line of facts: a name and its value. */
export function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-3 min-h-7 text-[12px]">
      <dt className="w-20 shrink-0 text-text-muted">{name}</dt>
      <dd className="min-w-0 flex items-center gap-1.5 text-text-base">{children}</dd>
    </div>
  );
}
