import { uiText } from "../../../../lib/i18n";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Loader2, ShieldAlert } from "lucide-react";
import { TrustSettingsList } from "../../../utilities/agent-sessions/NewSession";
import type { GitTrustItem, GitTrustState } from "./gitTypes";
import { errorText } from "./useGitRead";
import { displayKey, localRemotesText, trustSummary } from "./writeLogic";

/**
 * The notice above a folder that is not trusted for git actions, or whose
 * git settings changed since it was. "Review and trust" lists what git
 * would run and, when the folder is new, its agent settings too, then
 * records trust. `onTrusted` reads the trust again. With `session`, the
 * folder is that agent session's checkout, and `area` names where the
 * notice shows.
 */
export function TrustNotice({
  project,
  session,
  trust,
  onTrusted,
  area = "the Git area",
  className = "mx-4 mt-3",
}: {
  project: string;
  session?: string;
  trust: GitTrustState;
  onTrusted: () => void;
  area?: string;
  /** Spacing around the notice. */
  className?: string;
}) {
  const [reviewing, setReviewing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const accept = async () => {
    setBusy(true);
    setError(null);
    try {
      await invoke("git_trust_folder", {
        project,
        ...(session === undefined ? {} : { session }),
        settingsFingerprint: trust.folder.trusted ? null : trust.folder.fingerprint,
        gitFingerprint: trust.git.fingerprint,
      });
      setReviewing(false);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      onTrusted();
    }
  };

  return (
    <div role="region" aria-label={uiText("Folder trust")} className={`${className} rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base`}>
      <div className="flex items-start gap-2 flex-wrap">
        <ShieldAlert size={14} className="mt-0.5 shrink-0 text-warning" aria-hidden="true" />
        <p className="flex-1 min-w-[240px] leading-relaxed">
          <b>
            {trust.checkChanged
              ? uiText("Automatic changed how it checks git settings. Review and trust this folder again.")
              : trust.changed
                ? uiText("This repository's git settings or hooks changed since you trusted it, so {0} is read-only.", area)
                : uiText("This folder is not trusted, so {0} is read-only.", area)}
          </b>{" "}
          {uiText("Trusting it lets Automatic run git here the way your terminal does, with your own git settings and this repository's hooks and settings")}
          {trust.git.submodules > 0 ? uiText(", and its submodules' too") : ""}.{" "}
          {trustSummary(trust.git.items)}
          {localRemotesText(trust.git.localRemotes) !== null && <> {localRemotesText(trust.git.localRemotes)}</>}
          {trust.git.untrustable !== null && <span className="block mt-1 text-danger">{trust.git.untrustable}</span>}
        </p>
        {!reviewing && trust.git.untrustable === null && (
          <button
            type="button"
            onClick={() => setReviewing(true)}
            className="shrink-0 h-7 px-3 rounded-md bg-brand hover:bg-brand-hover text-[12px] text-white"
          >
            {uiText("Review and trust")}
          </button>
        )}
      </div>
      {reviewing && (
        <div className="mt-3 space-y-3">
          <p className="font-mono text-[11px] text-text-muted break-all">{trust.folder.folder}</p>
          <GitItemList items={trust.git.items} hooksPath={trust.git.hooksPath} truncated={trust.git.hooksTruncated} />
          {!trust.folder.trusted && (
            <div className="space-y-2">
              <p className="text-[12px] text-text-base">
                {uiText("Trusting the folder also lets agent sessions start here. The agent applies the folder's own settings:")}
              </p>
              <TrustSettingsList trust={trust.folder} />
            </div>
          )}
          <p className="text-[11px] text-text-muted">{uiText("You are asked again if these settings or hooks change.")}</p>
          {error !== null && <p className="text-[12px] text-danger">{error}</p>}
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setReviewing(false)}
              disabled={busy}
              className="h-7 px-3 rounded-md border border-border-strong/40 text-[12px] text-text-base hover:bg-surface-hover"
            >
              {uiText("Cancel")}
            </button>
            <button
              type="button"
              onClick={() => void accept()}
              disabled={busy}
              className="inline-flex items-center gap-1.5 h-7 px-3 rounded-md bg-brand hover:bg-brand-hover text-[12px] text-white disabled:opacity-40"
            >
              {busy && <Loader2 size={12} className="animate-spin" aria-hidden="true" />}
              {uiText("Trust this folder")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/** The repository's settings and hooks that git actions would run. */
function GitItemList({ items, hooksPath, truncated }: { items: GitTrustItem[]; hooksPath: string; truncated: boolean }) {
  if (items.length === 0) {
    return (
      <p className="text-[12px] text-text-base">
        {uiText("Neither this repository nor its submodules set anything of their own that runs a program. Git runs with your own git settings and hooks.")}
      </p>
    );
  }
  return (
    <div>
      <ul aria-label={uiText("What git would run")} className="rounded-md border border-border-strong/40 divide-y divide-border-strong/40 max-h-60 overflow-y-auto custom-scrollbar bg-bg-input">
        {items.map((item, i) => (
          <li key={i} className="flex gap-3 px-3 py-1.5 text-[12px]">
            <span className={`shrink-0 w-[160px] font-mono break-all ${item.risky ? "text-warning" : "text-text-base"}`}>
              {item.kind === "hook" ? uiText("{0} hook", item.name) : displayKey(item.name)}
              {item.submodule !== null && <span className="block font-sans text-[11px] text-text-muted">{uiText("in submodule")} {item.submodule}</span>}
            </span>
            <span className="font-mono text-[11px] text-text-base break-all">{item.detail}</span>
          </li>
        ))}
      </ul>
      <p className="mt-1 text-[11px] text-text-muted">
        {uiText("Settings that can run a program or send traffic elsewhere show first, in orange. Hooks from")} {hooksPath}
        {truncated ? uiText(". There are more hooks than show here.") : "."}
      </p>
    </div>
  );
}
