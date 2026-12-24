import { uiText } from "../lib/i18n";
import { useEffect, useState } from "react";
import { Loader2, RefreshCw, X } from "lucide-react";
import {
  type AssetSecurityCheck,
  type AssetSecurityCheckOutcome,
  type AssetSecurityScanRecord,
  getAssetSecurityCheckOutcome,
  getAssetSecurityStatus,
  listAssetSecurityChecks,
} from "../lib/assetSecurity";

interface SecurityScanBarProps {
  scan: AssetSecurityScanRecord | null;
  /** Name of the open asset, shown in the dialog title. */
  assetName: string;
  /** Re-reads the asset from disk and scans it again. */
  onRescan: () => Promise<void>;
  /** Shown in the dialog to say what the scan covered, when that is narrower than the asset. */
  scopeNote?: string;
  emptyLabel?: string;
  paddingClass?: string;
}

/**
 * The "Current Security Scan" bar shown above an asset. It shows the overall
 * result, and opens a dialog with each check and its outcome on request.
 */
export default function SecurityScanBar({
  scan,
  assetName,
  onRescan,
  scopeNote,
  emptyLabel = "No scan yet",
  paddingClass = "px-6",
}: SecurityScanBarProps) {
  const [dialogOpen, setDialogOpen] = useState(false);
  const [rescanning, setRescanning] = useState(false);
  const status = getAssetSecurityStatus(scan, { blockedLabel: "Danger" });

  const rescan = async () => {
    setRescanning(true);
    try {
      await onRescan();
    } finally {
      setRescanning(false);
    }
  };

  return (
    <div
      className={`${paddingClass} py-2.5 border-b border-border-strong/40 flex items-center gap-2 shrink-0 bg-bg-input/20`}
    >
      <span className="text-[10px] font-semibold text-text-muted tracking-wider uppercase">
        {uiText("Current Security Scan")}
      </span>
      <span className={`px-2 py-0.5 rounded-full border text-[11px] font-medium ${status.className}`}>
        {status.label}
      </span>
      <span className="text-[11px] text-text-muted">
        {scan ? new Date(scan.scanned_at).toLocaleString() : emptyLabel}
      </span>
      <div className="ml-auto flex items-center gap-1">
        <button
          onClick={rescan}
          disabled={rescanning}
          className="flex items-center gap-1 px-2 py-1 rounded text-[11px] text-text-muted hover:text-text-base hover:bg-bg-sidebar transition-colors disabled:opacity-50"
        >
          {rescanning ? <Loader2 size={12} className="animate-spin" /> : <RefreshCw size={12} />}
          {uiText("Re-scan")}
        </button>
        {scan && (
          <button
            onClick={() => setDialogOpen(true)}
            className="px-2 py-1 rounded text-[11px] text-brand hover:bg-bg-sidebar transition-colors"
          >
            {uiText("View checks")}
          </button>
        )}
      </div>
      {dialogOpen && scan && (
        <SecurityChecksDialog
          scan={scan}
          assetName={assetName}
          scopeNote={scopeNote}
          statusLabel={status.label}
          statusClass={status.className}
          onClose={() => setDialogOpen(false)}
        />
      )}
    </div>
  );
}

interface SecurityChecksDialogProps {
  scan: AssetSecurityScanRecord;
  assetName: string;
  scopeNote?: string;
  statusLabel: string;
  statusClass: string;
  onClose: () => void;
}

function SecurityChecksDialog({
  scan,
  assetName,
  scopeNote,
  statusLabel,
  statusClass,
  onClose,
}: SecurityChecksDialogProps) {
  const [checks, setChecks] = useState<AssetSecurityCheck[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    listAssetSecurityChecks()
      .then(setChecks)
      .catch((err: unknown) => setLoadError(uiText("Could not load the check list: {0}", String(err))));
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const checksRecorded = (scan.checks?.length ?? 0) > 0;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div className="absolute inset-0 bg-black/50" onClick={onClose} />
      <div
        role="dialog"
        aria-label={uiText("Security scan: {0}", assetName)}
        className="relative bg-bg-input border border-border-strong rounded-xl shadow-2xl w-full max-w-lg mx-4 max-h-[90vh] flex flex-col"
      >
        <div className="flex items-center justify-between px-5 py-4 border-b border-border-strong/40 shrink-0">
          <h2 className="text-[15px] font-semibold text-text-base truncate">
            {uiText("Security scan:")} {assetName}
          </h2>
          <button
            onClick={onClose}
            aria-label={uiText("Close")}
            className="p-1 text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded transition-colors"
          >
            <X size={16} />
          </button>
        </div>

        <div className="px-5 py-4 overflow-y-auto space-y-4">
          <div className="space-y-1">
            <div className="flex items-center gap-2 text-[12px] text-text-muted">
              <span className={`px-2 py-0.5 rounded-full border text-[11px] font-medium ${statusClass}`}>
                {statusLabel}
              </span>
              <span>{new Date(scan.scanned_at).toLocaleString()}</span>
              {checksRecorded && <span>· {scan.checks?.length} {uiText("checks")}</span>}
            </div>
            {scopeNote && <p className="text-[12px] text-text-muted">{scopeNote}</p>}
            {!checksRecorded && (
              <p className="text-[12px] text-text-muted">
                {uiText("This scan did not record which checks it ran. Re-scan to see them.")}
              </p>
            )}
          </div>

          {loadError && <p className="text-[12px] text-red-400">{loadError}</p>}
          {!checks && !loadError && (
            <div className="flex items-center gap-2 text-[12px] text-text-muted">
              <Loader2 size={12} className="animate-spin" /> {uiText("Loading checks")}
            </div>
          )}
          {checks && <CheckGroups checks={checks} scan={scan} />}
        </div>

        <div className="flex justify-end px-5 py-3 border-t border-border-strong/40 shrink-0">
          <button
            onClick={onClose}
            className="px-4 py-2 text-[13px] font-medium text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded-lg transition-colors"
          >
            {uiText("Done")}
          </button>
        </div>
      </div>
    </div>
  );
}

const OUTCOME_ORDER: Record<AssetSecurityCheckOutcome, number> = {
  blocked: 0,
  warning: 1,
  not_run: 2,
  passed: 3,
};

function CheckGroups({ checks, scan }: { checks: AssetSecurityCheck[]; scan: AssetSecurityScanRecord }) {
  const rows = checks
    .map((check) => ({ check, outcome: getAssetSecurityCheckOutcome(scan, check.code) }))
    .sort((a, b) => OUTCOME_ORDER[a.outcome] - OUTCOME_ORDER[b.outcome]);
  const knownCodes = new Set(checks.map((check) => check.code));
  const otherFindings = scan.findings.filter((finding) => !knownCodes.has(finding.code));

  return (
    <>
      <CheckGroup title={uiText("Checks that can block")} rows={rows.filter((row) => row.check.can_block)} scan={scan} />
      <CheckGroup title={uiText("Checks that only warn")} rows={rows.filter((row) => !row.check.can_block)} scan={scan} />
      {otherFindings.length > 0 && (
        <section>
          <h3 className="text-[10px] font-semibold text-text-muted tracking-wider uppercase mb-1.5">
            {uiText("Other findings")}
          </h3>
          <ul className="space-y-1 text-[12px] text-text-base">
            {otherFindings.map((finding, index) => (
              <li key={`${finding.code}-${index}`}>
                [{finding.severity}] {finding.code}: {finding.message}
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

interface CheckRowData {
  check: AssetSecurityCheck;
  outcome: AssetSecurityCheckOutcome;
}

function CheckGroup({ title, rows, scan }: { title: string; rows: CheckRowData[]; scan: AssetSecurityScanRecord }) {
  if (rows.length === 0) return null;
  return (
    <section>
      <h3 className="text-[10px] font-semibold text-text-muted tracking-wider uppercase mb-1.5">{title}</h3>
      <ul className="bg-bg-sidebar/40 border border-border-strong/40 rounded-lg divide-y divide-border-strong/30">
        {rows.map(({ check, outcome }) => (
          <li key={check.code} className="px-3 py-2">
            <div className="flex items-center justify-between gap-3">
              <span className="text-[13px] text-text-base">{check.title}</span>
              <OutcomePill outcome={outcome} />
            </div>
            <p className="text-[11px] text-text-muted mt-0.5">{check.description}</p>
            {scan.findings
              .filter((finding) => finding.code === check.code)
              .map((finding, index) => (
                <p key={index} className="text-[12px] text-text-base mt-1">
                  {finding.message}
                </p>
              ))}
          </li>
        ))}
      </ul>
    </section>
  );
}

const OUTCOME_STYLE: Record<AssetSecurityCheckOutcome, { label: string; className: string }> = {
  passed: { get label() { return uiText("Passed"); }, className: "bg-emerald-100 border-emerald-300/70 text-emerald-900" },
  warning: { get label() { return uiText("Warning"); }, className: "bg-amber-100 border-amber-400/70 text-amber-950" },
  blocked: { get label() { return uiText("Blocked"); }, className: "bg-red-100 border-red-300/70 text-red-900" },
  not_run: { get label() { return uiText("Not run"); }, className: "bg-bg-sidebar border-border-strong/40 text-text-muted" },
};

function OutcomePill({ outcome }: { outcome: AssetSecurityCheckOutcome }) {
  const style = OUTCOME_STYLE[outcome];
  return (
    <span className={`shrink-0 px-2 py-0.5 rounded-full border text-[11px] font-medium ${style.className}`}>
      {style.label}
    </span>
  );
}
