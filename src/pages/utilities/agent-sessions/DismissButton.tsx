import { X } from "lucide-react";

/** The X at the end of a message bar. `onClick` clears the message. `label` names it where several show at once. */
export default function DismissButton({ onClick, label = "Dismiss" }: { onClick: () => void; label?: string }) {
  return (
    <button type="button" onClick={onClick} aria-label={label} className="mt-0.5 shrink-0 text-text-muted hover:text-text-base">
      <X size={14} aria-hidden="true" />
    </button>
  );
}
