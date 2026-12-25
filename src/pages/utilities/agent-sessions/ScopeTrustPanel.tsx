import { useState } from "react";
import { Loader2, ShieldAlert } from "lucide-react";
import { trustButtonLabel, type TrustFailure, type UntrustedProject } from "../../../lib/orchestrators";
import { reviewFingerprint } from "../../../lib/agentSessions";
import { FolderGitList, TrustSettingsList } from "./TrustReview";

/**
 * Review and trust the folders of an orchestrator's scope projects that are
 * not trusted, all at once. Each project shows its folder and what the
 * folder's own agent settings and git repository would do. Trust covers
 * both. Every project starts chosen. The
 * user can leave one out, then trusts the rest with one button.
 *
 * Each project also has an Ignore button. An ignored folder stays untrusted
 * for this orchestrator: no worker starts there, and the orchestrator stops
 * asking about it. Ignored projects sit in a collapsed "Ignored" list, where
 * Stop ignoring brings one back. They are never chosen for trust. Ignoring
 * calls `onIgnore`; the caller saves it and reads the projects again.
 *
 * What showed when the panel opened is what was reviewed.
 * `projects` is read again while it is open, so a project whose settings or
 * git changed since, or one listed later, is marked changed and left out until
 * the user checks it again, which reviews what it shows now. The same goes
 * for one that was ignored then: an ignored project comes without its git. A trust only
 * ever sends fingerprints the user saw. A project that changed
 * on disk after that is refused by the backend and shows why, in
 * `failures`.
 */
export default function ScopeTrustPanel({
  projects,
  busy,
  failures,
  onTrust,
  onIgnore,
  onClose,
}: {
  /** Every untrusted project in scope. Ignored ones carry `ignored`. */
  projects: UntrustedProject[];
  busy: boolean;
  /** Projects the last trust left untrusted, and why. */
  failures: TrustFailure[];
  /** Trust the chosen projects, which are never ignored ones. */
  onTrust: (chosen: UntrustedProject[]) => void;
  /** Ignore the folders of `keys` (`ignored` true), or stop ignoring them (false). */
  onIgnore: (keys: string[], ignored: boolean) => void;
  onClose: () => void;
}) {
  const [skipped, setSkipped] = useState<Set<string>>(new Set());
  const [showIgnored, setShowIgnored] = useState(false);
  // Project key to the fingerprint of everything the user reviewed.
  const [reviewed, setReviewed] = useState<Map<string, string>>(
    () => new Map(projects.filter((p) => !p.ignored).map((p) => [p.key, reviewFingerprint(p.trust)])),
  );
  // Listed without what they would run, so none of these was reviewed.
  const [ignoredAtOpen] = useState<ReadonlySet<string>>(() => new Set(projects.filter((p) => p.ignored).map((p) => p.key)));
  const active = projects.filter((p) => !p.ignored);
  const ignored = projects.filter((p) => p.ignored);
  const changed = (p: UntrustedProject) => reviewed.get(p.key) !== reviewFingerprint(p.trust);
  const chosen = active.filter((p) => !skipped.has(p.key) && !changed(p));
  const toggle = (project: UntrustedProject) => {
    if (changed(project)) {
      // Checking a changed project reviews what it shows now.
      setReviewed((current) => new Map(current).set(project.key, reviewFingerprint(project.trust)));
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
        Workers apply each folder's own agent settings as soon as they start. Git actions in Automatic run its git
        hooks and settings. Trust a folder only if you trust everyone who can change it. Ignore leaves a folder untrusted, and the orchestrator stops asking about it.
      </p>
      {projects.length === 0 ? (
        <p className="text-text-base">Every project folder in scope is trusted.</p>
      ) : active.length === 0 ? (
        <p className="text-text-base">Every untrusted folder here is ignored. Workers will not start in them.</p>
      ) : (
        <ul className="space-y-3 max-h-[50vh] overflow-y-auto custom-scrollbar">
          {active.map((project) => {
            const failure = failures.find((f) => f.project === project.key);
            const isChanged = changed(project);
            return (
              <li key={project.key} className="rounded-md border border-border-strong/40 p-3 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <label className="flex min-w-0 items-center gap-2 text-[13px] text-text-base">
                    <input
                      type="checkbox"
                      checked={!isChanged && !skipped.has(project.key)}
                      onChange={() => toggle(project)}
                      disabled={busy}
                      className="accent-brand"
                    />
                    {project.name}
                  </label>
                  <button
                    type="button"
                    onClick={() => onIgnore([project.key], true)}
                    disabled={busy}
                    className="shrink-0 px-2 py-1 rounded-md text-[11px] border border-border-strong/40 text-text-base hover:bg-surface-hover disabled:opacity-40"
                  >
                    Ignore
                  </button>
                </div>
                {isChanged && (
                  <p className="text-warning">
                    {!reviewed.has(project.key) && ignoredAtOpen.has(project.key)
                      ? "You have not reviewed this folder yet. Check what it would run, then tick it to trust it."
                      : "Its settings changed after you opened this list. Check them again, then tick it to trust it."}
                  </p>
                )}
                <p className="font-mono text-[11px] text-text-muted break-all">{project.trust.folder}</p>
                <TrustSettingsList settings={project.trust.settings} />
                <FolderGitList git={project.trust.git} />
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
      {ignored.length > 0 && (
        <div className="space-y-2">
          <button
            type="button"
            aria-expanded={showIgnored}
            onClick={() => setShowIgnored((open) => !open)}
            className="text-[12px] text-text-muted hover:text-text-base"
          >
            Ignored ({ignored.length})
          </button>
          {showIgnored && (
            <ul className="space-y-2">
              {ignored.map((project) => (
                <li key={project.key} className="rounded-md border border-border-strong/40 p-3 space-y-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[13px] text-text-base">{project.name}</span>
                    <button
                      type="button"
                      onClick={() => onIgnore([project.key], false)}
                      disabled={busy}
                      className="shrink-0 px-2 py-1 rounded-md text-[11px] border border-border-strong/40 text-text-base hover:bg-surface-hover disabled:opacity-40"
                    >
                      Stop ignoring
                    </button>
                  </div>
                  <p className="font-mono text-[11px] text-text-muted break-all">{project.trust.folder}</p>
                </li>
              ))}
            </ul>
          )}
        </div>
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
        {active.length > 0 && (
          <button
            type="button"
            onClick={() => onTrust(chosen)}
            disabled={busy || chosen.length === 0}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40"
          >
            {busy && <Loader2 size={12} className="animate-spin" />}
            {trustButtonLabel(chosen.length, active.length)}
          </button>
        )}
      </div>
    </section>
  );
}
