import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Loader2, MoreHorizontal } from "lucide-react";
import { chooseDropdownSide } from "../../../../lib/dropdownPlacement";
import { useGitWrite } from "./useGitWrite";
import { BUSY_REASON, refNameProblem } from "./writeLogic";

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
  className = "",
}: {
  onClick: () => void;
  children: ReactNode;
  tone?: ActionTone;
  disabled?: boolean;
  title?: string;
  /** The accessible name, when it differs from the text. */
  label?: string;
  small?: boolean;
  /** Extra classes, such as the square inner corners of a split button's main half. */
  className?: string;
}) {
  const write = useGitWrite();
  const off = disabled || !write.canWrite || write.running !== null;
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={off}
      aria-label={label}
      title={write.blockedReason ?? (write.running !== null && !disabled ? BUSY_REASON : title)}
      className={`shrink-0 inline-flex items-center gap-1 rounded-md ${small ? "h-6 px-2 text-[11px]" : "h-7 px-3 text-[12px]"} ${TONE[tone]} disabled:opacity-40 disabled:cursor-not-allowed ${className}`}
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
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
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

/** Gap between the trigger and its menu, and between the menu and the window's edges. */
const MENU_GAP_PX = 4;
const MENU_EDGE_PX = 8;

/**
 * Where a row menu of `size` goes for a trigger at `anchor`, in viewport
 * pixels. It lines up with the trigger's right edge and opens below it,
 * flipping above when it does not fit below and there is more room above.
 * It then moves only as far as it must to stay inside the window. Pure.
 */
export function placeRowMenu(
  anchor: { top: number; bottom: number; right: number },
  size: { width: number; height: number },
  viewport: { width: number; height: number },
): { left: number; top: number } {
  const side = chooseDropdownSide(anchor, { top: 0, bottom: viewport.height }, size.height);
  const top = side === "above" ? anchor.top - MENU_GAP_PX - size.height : anchor.bottom + MENU_GAP_PX;
  const left = Math.max(MENU_EDGE_PX, Math.min(anchor.right - size.width, viewport.width - size.width - MENU_EDGE_PX));
  return { left, top: Math.max(MENU_EDGE_PX, Math.min(top, viewport.height - size.height - MENU_EDGE_PX)) };
}

/**
 * A row's "More" button and its Automatic list of actions. `trigger`
 * replaces the "More" icon, as for the header's Pull menu. `text` makes
 * it a small text button instead, as for "Open in editor".
 *
 * The menu is drawn in the document body at a fixed place, so the rounded
 * list box and the scrolling pane around a row cannot clip it. It closes on
 * a click outside it, Escape, a resize, or a scroll outside the menu, since a
 * fixed menu would otherwise drift away from its row.
 */
export function RowMenu({
  label,
  items,
  trigger,
  text,
  className = "",
}: {
  label: string;
  items: MenuItem[];
  trigger?: ReactNode;
  text?: string;
  /** Extra classes for the button, such as the square inner corners of a split button's toggle. */
  className?: string;
}) {
  const write = useGitWrite();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);

  useLayoutEffect(() => {
    if (!open) {
      setPosition(null);
      return;
    }
    const anchor = button.current?.getBoundingClientRect();
    const box = menu.current?.getBoundingClientRect();
    if (!anchor || !box) return;
    setPosition(placeRowMenu(anchor, box, { width: window.innerWidth, height: window.innerHeight }));
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const inside = (target: EventTarget | null) =>
      target instanceof Node && (button.current?.contains(target) === true || menu.current?.contains(target) === true);
    const onMouseDown = (e: MouseEvent) => {
      if (!inside(e.target)) setOpen(false);
    };
    const onScroll = (e: Event) => {
      if (!inside(e.target)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    const onResize = () => setOpen(false);
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("scroll", onScroll, true);
    document.addEventListener("keydown", onKey);
    window.addEventListener("resize", onResize);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onResize);
    };
  }, [open]);

  return (
    <div className="relative shrink-0">
      <button
        ref={button}
        type="button"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`${text !== undefined ? "h-6 px-2 text-[11px] text-text-base" : trigger === undefined ? "h-6 w-6 text-text-muted" : "h-7 w-7 text-text-muted"} inline-flex items-center justify-center rounded-md border border-border-strong/50 hover:text-text-base hover:bg-surface-hover ${className}`}
      >
        {text ?? trigger ?? <MoreHorizontal size={12} aria-hidden="true" />}
      </button>
      {open &&
        createPortal(
          <div
            ref={menu}
            style={{ left: position?.left ?? 0, top: position?.top ?? 0, visibility: position === null ? "hidden" : "visible" }}
            className="fixed w-52 max-h-[calc(100vh-16px)] overflow-y-auto custom-scrollbar z-50 p-1 rounded-lg border border-border-strong bg-bg-sidebar shadow-xl"
          >
            <div role="menu" aria-label={label}>
              {items.map((item) => {
                const off = (item.write === true && (!write.canWrite || write.running !== null)) || item.disabledReason !== undefined;
                return (
                  <button
                    key={item.label}
                    type="button"
                    role="menuitem"
                    disabled={off}
                    title={item.write === true ? (write.blockedReason ?? item.disabledReason ?? (write.running !== null ? BUSY_REASON : undefined)) : item.disabledReason}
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
          </div>,
          document.body,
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
