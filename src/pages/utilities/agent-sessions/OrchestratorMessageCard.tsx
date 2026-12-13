import { Workflow } from "lucide-react";

/**
 * A message one orchestrator sent another, in the recipient run's
 * transcript. Drawn from the event Automatic records when it delivers the
 * message, never from the model's text, so the sender shown is the real
 * one. The text is the sender's own words, shown as plain text.
 */
export default function OrchestratorMessageCard({ from, text }: { from: string; text: string }) {
  return (
    <section aria-label={`From ${from}`} className="flex justify-end">
      <div className="max-w-[80%] rounded-2xl px-4 py-2.5 text-[13px] break-words bg-bg-input border border-border-strong text-text-base space-y-1.5">
        <p className="flex items-center gap-1.5 text-[12px] text-text-muted">
          <Workflow size={12} className="shrink-0" aria-hidden="true" />
          From {from}
        </p>
        <p className="whitespace-pre-wrap leading-relaxed">{text}</p>
      </div>
    </section>
  );
}
