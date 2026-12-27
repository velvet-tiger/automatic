import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, FolderGit2 } from "lucide-react";
import { DropdownMenu } from "../../../../components/DropdownMenu";

/** What the picker's button says for `chosen` out of `available`. Pure. */
export function repositoryPickerText(available: readonly string[], chosen: readonly string[]): string {
  if (chosen.length === 0) return "Choose repositories";
  if (chosen.length === 1) return chosen[0]!;
  return chosen.length === available.length ? `All ${chosen.length} repositories` : `${chosen.length} repositories`;
}

/**
 * Chooses one or more of a project's repositories. Each row's check box
 * adds or removes that repository. "Only" picks it alone. With `minimum` 1
 * the last one cannot be removed. `locked` ones are always chosen.
 */
export function RepositoryPicker({
  available,
  chosen,
  onChange,
  minimum = 1,
  locked = [],
  disabled = false,
  className = "",
}: {
  available: readonly string[];
  chosen: readonly string[];
  onChange: (names: string[]) => void;
  minimum?: 0 | 1;
  locked?: readonly string[];
  disabled?: boolean;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (event: MouseEvent) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) setOpen(false);
    };
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);

  const set = (names: readonly string[]) => onChange(available.filter((name) => names.includes(name) || locked.includes(name)));
  const toggle = (name: string) => set(chosen.includes(name) ? chosen.filter((n) => n !== name) : [...chosen, name]);

  return (
    <div
      ref={root}
      className={`relative ${className}`}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open) return;
        e.stopPropagation();
        setOpen(false);
        button.current?.focus();
      }}
    >
      <button
        ref={button}
        type="button"
        aria-label={`Repositories: ${repositoryPickerText(available, chosen)}`}
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        className="inline-flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-border-strong/50 bg-bg-input text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-40"
      >
        <FolderGit2 size={13} className="text-text-muted" aria-hidden="true" />
        {repositoryPickerText(available, chosen)}
        <ChevronDown size={12} className="text-text-muted" aria-hidden="true" />
      </button>
      {open && (
        <DropdownMenu className="absolute left-0 z-50 min-w-60 max-h-72 overflow-y-auto custom-scrollbar rounded-lg border border-border-strong/40 bg-bg-sidebar p-1 shadow-lg">
          <ul aria-label="Repositories">
            {available.map((name) => {
              const on = chosen.includes(name);
              const fixed = locked.includes(name) || (on && chosen.length <= minimum);
              return (
                <li key={name} className="group flex items-center gap-1 rounded-md hover:bg-surface-hover">
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked={on}
                    aria-label={name}
                    disabled={fixed}
                    onClick={() => toggle(name)}
                    className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-left text-[12px] text-text-base"
                  >
                    <span className={`flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded border ${on ? "border-brand bg-brand text-white" : "border-border-strong/60"} ${fixed ? "opacity-60" : ""}`}>
                      {on && <Check size={10} aria-hidden="true" />}
                    </span>
                    <span className="truncate font-mono">{name}</span>
                  </button>
                  {locked.length === 0 && (
                    <button
                      type="button"
                      aria-label={`Only ${name}`}
                      onClick={() => {
                        set([name]);
                        setOpen(false);
                      }}
                      className="px-2 text-[11px] text-text-muted opacity-0 hover:text-text-base focus:opacity-100 group-hover:opacity-100"
                    >
                      Only
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
          {locked.length === 0 && chosen.length < available.length && (
            <button type="button" onClick={() => set(available)} className="mt-1 w-full rounded-md border-t border-border-strong/40 px-2 py-1.5 text-left text-[12px] text-text-muted hover:bg-surface-hover hover:text-text-base">
              Choose all
            </button>
          )}
        </DropdownMenu>
      )}
    </div>
  );
}
