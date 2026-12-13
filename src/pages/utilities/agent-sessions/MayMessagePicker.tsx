import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Plus, Workflow, X } from "lucide-react";
import { DropdownMenu } from "../../../components/DropdownMenu";

/** An orchestrator the picker can offer. */
export interface MessageTarget {
  id: string;
  name: string;
}

/**
 * The orchestrators an orchestrator may send messages to: each chosen one
 * with a button that removes it, and an Add button that opens Automatic's
 * list of the rest. `options` are the other orchestrators; `selected` holds
 * ids. A chosen id with no option, such as a deleted orchestrator, is not
 * shown.
 */
export default function MayMessagePicker({
  options,
  selected,
  onChange,
}: {
  options: MessageTarget[];
  selected: string[];
  onChange: (ids: string[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const chosen = options.filter((o) => selected.includes(o.id));
  const rest = options.filter((o) => !selected.includes(o.id));

  // A press outside closes the list.
  useEffect(() => {
    if (!open) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [open]);

  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "Escape") return;
    // Stop here, so an enclosing dialog does not also close.
    e.preventDefault();
    e.stopPropagation();
    setOpen(false);
    triggerRef.current?.focus();
  };

  return (
    <div className="space-y-1.5">
      {chosen.length > 0 && (
        <ul aria-label="Orchestrators it may message" className="flex flex-wrap gap-1.5">
          {chosen.map((o) => (
            <li
              key={o.id}
              className="flex items-center gap-1 pl-2 pr-1 py-0.5 rounded-full bg-bg-input border border-border-strong/40 text-[12px] text-text-base"
            >
              <Workflow size={11} className="shrink-0 text-text-muted" aria-hidden="true" />
              <span className="truncate">{o.name}</span>
              <button
                type="button"
                aria-label={`Stop messaging ${o.name}`}
                title="Remove"
                onClick={() => onChange(selected.filter((id) => id !== o.id))}
                className="p-0.5 rounded-full text-text-muted hover:text-text-base hover:bg-bg-sidebar"
              >
                <X size={11} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div ref={rootRef} className="relative inline-block">
        {/* type="button": this control sits inside a <form>, where an untyped button would submit it. */}
        <button
          ref={triggerRef}
          type="button"
          aria-haspopup="listbox"
          aria-expanded={open}
          disabled={rest.length === 0}
          onClick={() => setOpen((v) => !v)}
          className="flex items-center gap-1 text-[12px] font-medium text-brand hover:text-brand-hover disabled:text-text-muted disabled:cursor-default"
        >
          <Plus size={12} aria-hidden="true" /> Add an orchestrator
        </button>
        {open && (
          <DropdownMenu className="absolute left-0 w-64 bg-bg-sidebar border border-border-strong rounded-lg shadow-xl z-50 max-h-60 overflow-y-auto">
            <div role="listbox" aria-label="Orchestrators" onKeyDown={onListKeyDown} className="py-1">
              {rest.map((o) => (
                <button
                  key={o.id}
                  type="button"
                  role="option"
                  aria-selected={false}
                  onClick={() => {
                    onChange([...selected, o.id]);
                    setOpen(false);
                  }}
                  className="w-full flex items-center gap-2 px-3 py-1.5 text-left text-[12px] text-text-base hover:bg-bg-input"
                >
                  <Workflow size={12} className="shrink-0 text-text-muted" aria-hidden="true" />
                  <span className="truncate">{o.name}</span>
                </button>
              ))}
            </div>
          </DropdownMenu>
        )}
      </div>
    </div>
  );
}
