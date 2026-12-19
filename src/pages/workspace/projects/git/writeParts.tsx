import { useEffect, useRef, useState, type ReactNode } from "react";
import { Loader2, MoreHorizontal } from "lucide-react";
import { DropdownMenu } from "../../../../components/DropdownMenu";
import { useGitWrite } from "./useGitWrite";
import { refNameProblem } from "./writeLogic";

export type ActionTone = "default" | "primary" | "danger";

const TONE: Record<ActionTone, string> = {
  default: "border border-border-strong/50 text-text-base hover:bg-surface-hover",
  primary: "bg-brand hover:bg-brand-hover text-white",
  danger: "border border-border-strong/50 text-danger hover:bg-danger/10",
};

/**
 * A button for a git action. It is off while the folder is not trusted,
 * with the reason as its tooltip, and while another action runs.
 */
export function ActionButton({
  onClick,
  children,
  tone = "default",
  disabled = false,
  title,
  label,
  small = true,
}: {
  onClick: () => void;
  children: ReactNode;
  tone?: ActionTone;
  disabled?: boolean;
  title?: string;
  /** The accessible name, when it differs from the text. */
  label?: string;
  small?: boolean;
}) {
  const write = useGitWrite();
  const off = disabled || !write.canWrite || write.running !== null;
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={off}
      aria-label={label}
      title={write.blockedReason ?? title}
      className={`shrink-0 inline-flex items-center gap-1 rounded-md ${small ? "h-6 px-2 text-[11px]" : "h-7 px-3 text-[12px]"} ${TONE[tone]} disabled:opacity-40 disabled:cursor-not-allowed`}
    >
      {children}
    </button>
  );
}

/** A question asked in place before an action that loses work. */
export function ConfirmPanel({
  label,
  children,
  confirm,
  tone = "danger",
  onConfirm,
  onCancel,
}: {
  label: string;
  children: ReactNode;
  confirm: string;
  tone?: ActionTone;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const write = useGitWrite();
  return (
    <div role="alertdialog" aria-label={label} className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
      {children}
      <div className="flex justify-end gap-2">
        <button type="button" onClick={onCancel} className="h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover">
          Cancel
        </button>
        <ActionButton tone={tone} onClick={onConfirm}>
          {write.running !== null && <Loader2 size={11} className="animate-spin" aria-hidden="true" />}
          {confirm}
        </ActionButton>
      </div>
    </div>
  );
}

/**
 * A one-line name form for a new branch or tag: the name, any `extra`
 * fields, and a submit button that stays off until the name is one git
 * takes.
 */
export function NameForm({
  label,
  submit,
  initial = "",
  placeholder,
  extra,
  onSubmit,
  onCancel,
}: {
  label: string;
  submit: string;
  initial?: string;
  placeholder?: string;
  extra?: ReactNode;
  onSubmit: (name: string) => void;
  onCancel: () => void;
}) {
  const [name, setName] = useState(initial);
  const problem = refNameProblem(name);
  const changed = name.trim() !== initial.trim();
  return (
    <form
      aria-label={label}
      onSubmit={(e) => {
        e.preventDefault();
        if (problem === null && changed) onSubmit(name.trim());
      }}
      className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]"
    >
      <input
        type="text"
        value={name}
        autoFocus
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onCancel()}
        placeholder={placeholder}
        aria-label={`${label}: name`}
        className="w-full h-7 px-2 rounded-md border border-border-strong/50 bg-bg-input font-mono text-[12px] text-text-base focus:outline-none focus:border-brand/60"
      />
      {name.trim() !== "" && problem !== null && <p className="text-[11px] text-warning">{problem}</p>}
      {extra}
      <div className="flex justify-end gap-2">
        <button type="button" onClick={onCancel} className="h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover">
          Cancel
        </button>
        <SubmitButton disabled={problem !== null || !changed}>{submit}</SubmitButton>
      </div>
    </form>
  );
}

/** A form's submit button, off like an {@link ActionButton}. */
export function SubmitButton({ children, disabled = false }: { children: ReactNode; disabled?: boolean }) {
  const write = useGitWrite();
  return (
    <button
      type="submit"
      disabled={disabled || !write.canWrite || write.running !== null}
      title={write.blockedReason ?? undefined}
      className="inline-flex items-center gap-1 h-6 px-2 rounded-md bg-brand hover:bg-brand-hover text-[11px] text-white disabled:opacity-40 disabled:cursor-not-allowed"
    >
      {write.running !== null && <Loader2 size={11} className="animate-spin" aria-hidden="true" />}
      {children}
    </button>
  );
}

/** A labelled checkbox for an action's option. */
export function OptionBox({ label, checked, onChange, disabled = false }: { label: string; checked: boolean; onChange: (checked: boolean) => void; disabled?: boolean }) {
  return (
    <label className="flex items-center gap-1.5 text-[12px] text-text-muted">
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} className="accent-brand" />
      {label}
    </label>
  );
}

export interface MenuItem {
  label: string;
  onSelect: () => void;
  /** Needs a trusted folder. A plain item, such as Copy name, works in any. */
  write?: boolean;
  danger?: boolean;
  /** Off for this reason, which shows as its tooltip. */
  disabledReason?: string;
}

/**
 * A row's "More" button and its Automatic list of actions. `trigger`
 * replaces the "More" icon, as for the header's Pull menu. `text` makes
 * it a small text button instead, as for "Open in editor".
 */
export function RowMenu({ label, items, trigger, text }: { label: string; items: MenuItem[]; trigger?: ReactNode; text?: string }) {
  const write = useGitWrite();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);
  return (
    <div ref={root} className="relative shrink-0">
      <button
        type="button"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`${text !== undefined ? "h-6 px-2 text-[11px] text-text-base" : trigger === undefined ? "h-6 w-6 text-text-muted" : "h-7 w-7 text-text-muted"} inline-flex items-center justify-center rounded-md border border-border-strong/50 hover:text-text-base hover:bg-surface-hover`}
      >
        {text ?? trigger ?? <MoreHorizontal size={12} aria-hidden="true" />}
      </button>
      {open && (
        <DropdownMenu className="absolute right-0 mt-1 w-52 z-50 p-1 rounded-lg border border-border-strong bg-bg-sidebar shadow-xl">
          <div role="menu" aria-label={label}>
            {items.map((item) => {
              const off = (item.write === true && (!write.canWrite || write.running !== null)) || item.disabledReason !== undefined;
              return (
                <button
                  key={item.label}
                  type="button"
                  role="menuitem"
                  disabled={off}
                  title={item.write === true ? (write.blockedReason ?? item.disabledReason) : item.disabledReason}
                  onClick={() => {
                    setOpen(false);
                    item.onSelect();
                  }}
                  className={`w-full text-left px-2.5 py-1.5 rounded text-[12px] ${item.danger ? "text-danger" : "text-text-base"} hover:bg-bg-input disabled:opacity-40 disabled:cursor-not-allowed`}
                >
                  {item.label}
                </button>
              );
            })}
          </div>
        </DropdownMenu>
      )}
    </div>
  );
}

/** Copy `text`, then show "Copied" on the caller's control for a moment. */
export function useCopy(): { copied: string | null; copy: (text: string) => void } {
  const [copied, setCopied] = useState<string | null>(null);
  useEffect(() => {
    if (copied === null) return;
    const t = setTimeout(() => setCopied(null), 1500);
    return () => clearTimeout(t);
  }, [copied]);
  return {
    copied,
    copy: (text: string) => {
      void navigator.clipboard?.writeText(text).then(() => setCopied(text));
    },
  };
}
