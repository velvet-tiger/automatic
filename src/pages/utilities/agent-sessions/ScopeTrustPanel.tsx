import { useState } from "react";
import { Loader2, ShieldAlert } from "lucide-react";
import { trustButtonLabel, type TrustFailure, type UntrustedProject } from "../../../lib/orchestrators";
import { TrustSettingsList } from "./NewSession";

/**
 * Review and trust the folders of an orchestrator's scope projects that are
 * not trusted, all at once. Each project shows its folder and what the
 * folder's own agent settings would do. Every project starts chosen. The
 * user can leave one out, then trusts the rest with one button.
 *
 * The fingerprints shown when the panel opened are the ones reviewed.
 * `projects` is read again while it is open, so a project whose settings
 * changed since, or one listed later, is marked changed and left out until
 * the user checks it again, which reviews what it shows now. A trust only
 * ever sends a fingerprint the user saw. A project whose settings changed
 * on disk after that is refused by the backend and shows why, in
 * `failures`.
 */
export default function ScopeTrustPanel({
  projects,
  busy,
  failures,
  onTrust,
  onClose,
}: {
  projects: UntrustedProject[];
  busy: boolean;
  /** Projects the last trust left untrusted, and why. */
  failures: TrustFailure[];
  onTrust: (chosen: UntrustedProject[]) => void;
  onClose: () => void;
}) {
  const [skipped, setSkipped] = useState<Set<string>>(new Set());
  // Project key to the fingerprint the user reviewed.
  const [reviewed, setReviewed] = useState<Map<string, string>>(
    () => new Map(projects.map((p) => [p.key, p.trust.fingerprint])),
  );
  const changed = (p: UntrustedProject) => reviewed.get(p.key) !== p.trust.fingerprint;
  const chosen = projects.filter((p) => !skipped.has(p.key) && !changed(p));
  const toggle = (project: UntrustedProject) => {
    if (changed(project)) {
      // Checking a changed project reviews what it shows now.
      setReviewed((current) => new Map(current).set(project.key, project.trust.fingerprint));
      setSkipped((current) => {
        const next = new Set(current);
        next.delete(project.key);
        return next;
      });
      return;
    }
    setSkipped((current) => {
      const next = new Set(current);
      if (next.has(project.key)) next.delete(project.key);
      else next.add(project.key);
      return next;
    });
  };

  return (
    <section
      aria-label="Trust project folders"
      className="rounded-lg border border-border-strong/40 bg-bg-input p-4 space-y-3 text-[12px]"
    >
      <div className="flex items-center gap-2 text-[13px] font-medium text-text-base">
        <ShieldAlert size={15} className="text-warning" aria-hidden="true" />
        Trust these project folders?
      </div>
      <p className="text-text-muted">
        Workers apply each folder's own settings as soon as they start. Trust a folder only if you trust everyone who
        can change it.
      </p>
      {projects.length === 0 ? (
        <p className="text-text-base">Every project folder in scope is trusted.</p>
      ) : (
        <ul className="space-y-3 max-h-[50vh] overflow-y-auto custom-scrollbar">
          {projects.map((project) => {
            const failure = failures.find((f) => f.project === project.key);
            const isChanged = changed(project);
            return (
              <li key={project.key} className="rounded-md border border-border-strong/40 p-3 space-y-2">
                <label className="flex items-center gap-2 text-[13px] text-text-base">
                  <input
                    type="checkbox"
                    checked={!isChanged && !skipped.has(project.key)}
                    onChange={() => toggle(project)}
                    disabled={busy}
                    className="accent-brand"
                  />
                  {project.name}
                </label>
                {isChanged && (
                  <p className="text-warning">
                    Its settings changed after you opened this list. Check them again, then tick it to trust it.
                  </p>
                )}
                <p className="font-mono text-[11px] text-text-muted break-all">{project.trust.folder}</p>
                <TrustSettingsList trust={project.trust} />
                {failure && (
                  <p role="alert" className="text-danger break-words">
                    Not trusted: {failure.error}
                  </p>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <div className="flex justify-end gap-2">
        <button
          type="button"
          onClick={onClose}
          disabled={busy}
          className="px-3 py-1.5 rounded-md text-[12px] border border-border-strong/40 text-text-base hover:bg-surface-hover"
        >
          Close
        </button>
        {projects.length > 0 && (
          <button
            type="button"
            onClick={() => onTrust(chosen)}
            disabled={busy || chosen.length === 0}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40"
          >
            {busy && <Loader2 size={12} className="animate-spin" />}
            {trustButtonLabel(chosen.length, projects.length)}
          </button>
        )}
      </div>
    </section>
  );
}
