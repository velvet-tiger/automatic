/**
 * Two-line skill label: the human name on top, the machine name beneath in
 * small muted monospace. When there is no distinct human name, shows the
 * machine name once.
 */
export function SkillLabel({ machineName, displayName }: { machineName: string; displayName?: string }) {
  if (!displayName) {
    return <div className="text-[13px] font-medium text-text-base truncate font-mono">{machineName}</div>;
  }
  return (
    <>
      <div className="text-[13px] font-medium text-text-base truncate">{displayName}</div>
      <div className="text-[11px] text-text-muted truncate font-mono mt-0.5">{machineName}</div>
    </>
  );
}
