import type { ButtonHTMLAttributes, ReactNode } from "react";
import { AgentMark } from "../AgentMark";

/** Small building blocks shared by the rail's panels, in the app's design tokens. */

/** One row of a panel: a title, an optional detail line, and actions on the right. */
export function Item({ title, detail, mono = false, onOpen, openLabel, children }: {
  title: ReactNode;
  detail?: ReactNode;
  mono?: boolean;
  /** Opens what the row names. When set, the title and detail are a button. */
  onOpen?: () => void;
  /** That button's name for screen readers. */
  openLabel?: string;
  /** Actions and badges on the right. */
  children?: ReactNode;
}) {
  const text = (
    <>
      <div className={`truncate text-text-base ${mono ? "font-mono text-[11px]" : ""}`}>{title}</div>
      {detail && <div className="truncate text-[11px] text-text-muted mt-0.5">{detail}</div>}
    </>
  );
  return (
    <li className="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-bg-input">
      {onOpen ? (
        <button type="button" onClick={onOpen} aria-label={openLabel} className="flex-1 min-w-0 text-left">
          {text}
        </button>
      ) : (
        <div className="flex-1 min-w-0">{text}</div>
      )}
      {children}
    </li>
  );
}

/** A list of panel rows, named for screen readers by `label`. */
export function List({ label, children }: { label?: string; children: ReactNode }) {
  return (
    <ul aria-label={label} className="space-y-px">
      {children}
    </ul>
  );
}

/** A small uppercase heading inside a panel. */
export function Sub({ children }: { children: ReactNode }) {
  return (
    <h3 className="px-2 pt-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">{children}</h3>
  );
}

/** A boxed note: plain, a warning, or an error. */
export function Note({ tone = "plain", children }: { tone?: "plain" | "warn" | "error"; children: ReactNode }) {
  const toneClass =
    tone === "warn"
      ? "border-warning/35 bg-warning/10 text-warning"
      : tone === "error"
        ? "border-danger/30 bg-danger/10 text-danger"
        : "border-border-strong/40 bg-bg-input text-text-muted";
  return <p className={`mx-2 my-1.5 px-2.5 py-2 rounded-md border text-[11px] leading-relaxed ${toneClass}`}>{children}</p>;
}

/** A small panel button. `primary` uses the brand colour. `asksAgent` marks one that messages the agent. */
export function Act({
  primary = false,
  asksAgent = false,
  className = "",
  children,
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean; asksAgent?: boolean }) {
  return (
    <button
      type="button"
      {...props}
      className={`shrink-0 px-2 py-0.5 rounded-[5px] text-[11px] transition-colors disabled:opacity-40 ${
        primary
          ? "bg-brand hover:bg-brand-hover text-white border border-brand"
          : "border border-border-strong/40 bg-bg-input text-text-base hover:bg-surface-hover"
      } ${className}`}
    >
      {asksAgent && <AgentMark />}
      {children}
    </button>
  );
}

/** A row of panel buttons. */
export function Actions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap gap-1.5 px-2 py-1.5">{children}</div>;
}

/** The muted line a panel shows while it loads, or when it has nothing. */
export function Muted({ children }: { children: ReactNode }) {
  return <p className="px-2 py-1.5 text-[11px] text-text-muted">{children}</p>;
}

/** A dot in the chip and server rows. */
export function Dot({ tone }: { tone: "good" | "bad" | "idle" }) {
  const cls = tone === "good" ? "bg-success" : tone === "bad" ? "bg-danger" : "bg-text-muted";
  return <span aria-hidden="true" className={`inline-block h-1.5 w-1.5 shrink-0 rounded-full ${cls}`} />;
}
