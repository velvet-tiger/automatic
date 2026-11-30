/**
 * WhatsNewModal — shows the release notes once after the app updates.
 *
 * `get_whats_new` decides what to do. A fresh install is recorded without a
 * modal, because the first-run wizard greets those users. An update with
 * changelog notes shows them until the user presses OK, which records the
 * running version as seen. A settings file that cannot be read shows
 * nothing: the settings banner is already on screen, and the version could
 * not be recorded.
 */
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Sparkles } from "lucide-react";
import { MarkdownPreview } from "./MarkdownPreview";

type WhatsNewResponse =
  | { version: string; action: "none" }
  | { version: string; action: "record" }
  | { version: string; action: "show"; notes: string };

interface WhatsNewModalProps {
  /**
   * True once the app knows whether the first-run wizard shows. The check
   * waits for it, and must run before the wizard finishes: the wizard sets
   * `wizard_completed`, which would make a fresh install look like an update.
   */
  ready: boolean;
  /** True while the first-run wizard is on screen. The modal waits behind it. */
  hidden: boolean;
}

export default function WhatsNewModal({ ready, hidden }: WhatsNewModalProps) {
  const [release, setRelease] = useState<{ version: string; notes: string } | null>(null);
  const checked = useRef(false);

  useEffect(() => {
    if (!ready || checked.current) return;
    checked.current = true;
    invoke<WhatsNewResponse>("get_whats_new")
      .then((response) => {
        if (response.action === "show") {
          setRelease({ version: response.version, notes: response.notes });
        } else if (response.action === "record") {
          return invoke("mark_whats_new_seen");
        }
      })
      .catch((e: unknown) => console.error("[whats-new] release notes check failed:", e));
  }, [ready]);

  useEffect(() => {
    if (release === null || hidden) return;
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") void dismiss();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  });

  async function dismiss() {
    setRelease(null);
    try {
      await invoke("mark_whats_new_seen");
    } catch (e) {
      // The modal shows again on the next launch, which is the safe outcome.
      console.error("[whats-new] could not record the seen version:", e);
    }
  }

  if (hidden || release === null) return null;

  const title = `What's new in ${release.version}`;
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center" style={{ background: "rgba(0,0,0,0.6)" }}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="flex flex-col bg-bg-sidebar border border-border-strong/40 rounded-xl shadow-2xl overflow-hidden"
        style={{ width: "min(720px, 92vw)", maxHeight: "85vh" }}
      >
        <div className="flex items-center gap-2 px-5 py-3 border-b border-border-strong flex-shrink-0">
          <Sparkles size={14} className="text-text-muted" />
          <span className="text-[13px] font-medium text-text-base">{title}</span>
        </div>
        <div className="flex-1 overflow-y-auto custom-scrollbar bg-bg-base min-h-0">
          <MarkdownPreview content={release.notes} />
        </div>
        <div className="flex justify-end px-5 py-3 border-t border-border-strong/40 flex-shrink-0">
          <button
            onClick={() => void dismiss()}
            autoFocus
            className="px-4 py-2 text-[13px] font-medium bg-brand hover:bg-brand-hover text-white rounded-lg transition-colors"
          >
            OK
          </button>
        </div>
      </div>
    </div>
  );
}
