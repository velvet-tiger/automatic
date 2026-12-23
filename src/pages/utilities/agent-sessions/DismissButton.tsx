import { X } from "lucide-react";

/** The X at the end of a message bar. `onClick` clears the message. */
export default function DismissButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} aria-label="Dismiss" className="mt-0.5 shrink-0 text-text-muted hover:text-text-base">
      <X size={14} aria-hidden="true" />
    </button>
  );
}
