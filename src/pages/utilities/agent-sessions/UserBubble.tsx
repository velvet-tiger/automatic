import { useState } from "react";
import { Download } from "lucide-react";
import { saveAttachment, type SentAttachment } from "../../../lib/agentSessions";
import AttachmentImage from "./AttachmentImage";

/**
 * A message the user sent, on the right of the chat. Its attached files show
 * below it, images with a preview, each with a button that saves a copy.
 */
export default function UserBubble({ text, attachments = [] }: { text: string; attachments?: SentAttachment[] }) {
  const [saveError, setSaveError] = useState<string | null>(null);

  const save = async (file: SentAttachment) => {
    setSaveError(null);
    try {
      await saveAttachment(file);
    } catch (e: unknown) {
      setSaveError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div className="flex flex-col items-end gap-1">
      {text.trim() !== "" && (
        <div className="max-w-[80%] rounded-2xl px-4 py-2.5 text-[13px] leading-relaxed whitespace-pre-wrap break-words bg-bg-input border border-border-strong text-text-base ui2:border-transparent ui2:bg-selected">
          {text}
        </div>
      )}
      {attachments.length > 0 && (
        <ul aria-label="Attached files" className="flex flex-wrap items-end justify-end gap-2 max-w-[80%]">
          {attachments.map((file) => (
            <li
              key={file.path}
              className="flex flex-wrap items-center justify-end gap-1 min-w-0 max-w-[240px] text-[12px] text-text-muted"
            >
              <AttachmentImage
                name={file.name}
                path={file.path}
                className="max-w-full max-h-40 rounded-md border border-border-strong/40 object-contain"
              />
              <span className="flex items-center gap-1 min-w-0 max-w-full">
                <span className="truncate" title={file.name}>
                  {file.name}
                </span>
                <button
                  type="button"
                  onClick={() => void save(file)}
                  title={`Download ${file.name}`}
                  aria-label={`Download ${file.name}`}
                  className="flex items-center justify-center w-5 h-5 shrink-0 rounded hover:bg-surface-hover hover:text-text-base"
                >
                  <Download size={12} />
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}
      {saveError && (
        <p role="alert" className="max-w-[80%] text-[12px] text-danger break-words">
          {saveError}
        </p>
      )}
    </div>
  );
}
