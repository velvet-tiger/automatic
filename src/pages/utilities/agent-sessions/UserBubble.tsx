import { uiText } from "../../../lib/i18n";
import { FileText } from "lucide-react";

/** A message the user sent, on the right of the chat, with its attached files' names. */
export default function UserBubble({ text, attachments = [] }: { text: string; attachments?: string[] }) {
  return (
    <div className="flex flex-col items-end gap-1">
      {text.trim() !== "" && (
        <div className="max-w-[80%] rounded-2xl px-4 py-2.5 text-[13px] leading-relaxed whitespace-pre-wrap break-words bg-bg-input border border-border-strong text-text-base">
          {text}
        </div>
      )}
      {attachments.length > 0 && (
        <ul aria-label={uiText("Attached files")} className="flex flex-wrap justify-end gap-1.5 max-w-[80%]">
          {attachments.map((name, i) => (
            <li key={i} className="flex items-center gap-1 min-w-0 text-[12px] text-text-muted">
              <FileText size={12} className="shrink-0" />
              <span className="truncate">{name}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
