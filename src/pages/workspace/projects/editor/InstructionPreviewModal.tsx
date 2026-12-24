import { uiText } from "../../../../lib/i18n";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Eye, X } from "lucide-react";
import { MarkdownPreview } from "../../../../components/MarkdownPreview";
import type { InstructionPreview } from "../types";

interface InstructionPreviewModalProps {
  /** local_key of the open project. */
  projectKey: string;
  /** True when the open file has edits that are not saved yet. */
  hasUnsavedEdits: boolean;
  onClose: () => void;
}

/**
 * Markdown renderers show HTML comments as text.  The rendered view drops
 * lines that hold only a comment (Automatic's section markers); the plain
 * text view keeps them, so the exact file is one click away.
 */
export function withoutCommentLines(content: string): string {
  return content
    .split("\n")
    .filter((line) => !/^\s*<!--.*-->\s*$/.test(line))
    .join("\n");
}

type LoadState =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ready"; preview: InstructionPreview };

/**
 * Shows the instruction files the next sync writes, with every rule
 * included, without writing anything.  Reads `preview_instruction_files`,
 * which runs the same composition code as sync.
 */
export function InstructionPreviewModal({ projectKey, hasUnsavedEdits, onClose }: InstructionPreviewModalProps) {
  const [state, setState] = useState<LoadState>({ kind: "loading" });
  const [selected, setSelected] = useState<string | null>(null);
  const [plainText, setPlainText] = useState(false);

  useEffect(() => {
    let cancelled = false;
    invoke<string>("preview_instruction_files", { name: projectKey })
      .then((raw) => {
        if (cancelled) return;
        const preview = JSON.parse(raw) as InstructionPreview;
        setState({ kind: "ready", preview });
        setSelected(preview.files[0]?.filename ?? null);
      })
      .catch((e: unknown) => {
        if (!cancelled) setState({ kind: "error", message: String(e) });
      });
    return () => {
      cancelled = true;
    };
  }, [projectKey]);

  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [onClose]);

  const preview = state.kind === "ready" ? state.preview : null;
  const file = preview?.files.find((f) => f.filename === selected) ?? null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center"
      style={{ background: "rgba(0,0,0,0.6)" }}
      onClick={(e) => { if (e.target === e.currentTarget) onClose(); }}
    >
      <div
        role="dialog"
        aria-label={uiText("Preview instruction files")}
        className="flex flex-col bg-bg-sidebar border border-border-strong/40 rounded-xl shadow-2xl overflow-hidden"
        style={{ width: "min(900px, 92vw)", height: "85vh" }}
      >
        <div className="flex items-center justify-between px-5 py-3 border-b border-border-strong flex-shrink-0">
          <div className="flex items-center gap-2">
            <Eye size={14} className="text-text-muted" />
            <span className="text-[13px] font-medium text-text-base">{uiText("What the next sync writes")}</span>
          </div>
          <button onClick={onClose} aria-label={uiText("Close")} className="text-text-muted hover:text-text-base transition-colors">
            <X size={16} />
          </button>
        </div>

        {state.kind === "loading" && (
          <p className="px-5 py-4 text-[13px] text-text-muted">{uiText("Building the preview…")}</p>
        )}
        {state.kind === "error" && (
          <p role="alert" className="px-5 py-4 text-[13px] text-danger">
            {uiText("The preview could not be built:")} {state.message}
          </p>
        )}

        {preview && (
          <>
            <div className="px-5 py-2.5 border-b border-border-strong/40 space-y-1 flex-shrink-0">
              <p className="text-[12px] text-text-muted">
                {uiText("This shows your saved instructions with every rule added. Nothing is written until you sync.")}
              </p>
              {hasUnsavedEdits && (
                <p className="text-[12px] text-warning">{uiText("Save your edits to see them here.")}</p>
              )}
              {preview.silent && (
                <p className="text-[12px] text-text-muted">
                  {uiText("Silent mode is on, so sync writes these files inside .automatic/silent, not the project folder.")}
                </p>
              )}
              {preview.notes.map((note) => (
                <p key={note} className="text-[12px] text-text-muted">{note}</p>
              ))}
            </div>

            {preview.files.length === 0 ? (
              <p className="px-5 py-4 text-[13px] text-text-muted italic">
                {uiText("No instruction files to write. Add agent tools on the Agents tab first.")}
              </p>
            ) : (
              <>
                <div className="flex items-center justify-between gap-3 px-5 py-2 border-b border-border-strong/40 flex-shrink-0">
                  {preview.files.length > 1 ? (
                    <label className="flex items-center gap-2 text-[12px] text-text-muted">
                      {uiText("File")}
                      <select
                        value={selected ?? ""}
                        onChange={(e) => setSelected(e.target.value)}
                        className="bg-bg-input border border-border-strong/40 rounded px-2 py-1 text-[12px] text-text-base"
                      >
                        {preview.files.map((f) => (
                          <option key={f.filename} value={f.filename}>
                            {f.filename} ({f.agents.join(", ")})
                          </option>
                        ))}
                      </select>
                    </label>
                  ) : (
                    <span className="text-[12px] text-text-muted">
                      {file?.filename} ({file?.agents.join(", ")})
                    </span>
                  )}
                  <label className="flex items-center gap-1.5 text-[12px] text-text-muted">
                    <input type="checkbox" checked={plainText} onChange={(e) => setPlainText(e.target.checked)} />
                    {uiText("Show plain text")}
                  </label>
                </div>

                <div className="flex-1 overflow-y-auto custom-scrollbar bg-bg-base min-h-0">
                  {file && file.content === null && (
                    <p className="p-4 text-[13px] text-text-muted">{file.reason ?? uiText("Sync leaves this file unchanged.")}</p>
                  )}
                  {file && file.content !== null && file.content.trim() === "" && (
                    <p className="p-4 text-[13px] text-text-muted italic">{uiText("Sync writes this file empty.")}</p>
                  )}
                  {file && file.content !== null && file.content.trim() !== "" && (
                    plainText
                      ? <pre className="p-4 font-mono text-[12px] text-text-base whitespace-pre-wrap">{file.content}</pre>
                      : <MarkdownPreview content={withoutCommentLines(file.content)} />
                  )}
                </div>
              </>
            )}
          </>
        )}
      </div>
    </div>
  );
}
