interface SkillLabelProps {
  /** The skill's folder name, which agents and config files use. */
  machineName: string;
  /** The frontmatter name, when it differs from the machine name. */
  displayName?: string;
}

/**
 * Two-line skill label: the human name on top, the machine name beneath in
 * small muted monospace. When there is no distinct human name, shows the
 * machine name once.
 */
export function SkillLabel({ machineName, displayName }: SkillLabelProps) {
  return (
    <>
      <div className="text-[13px] font-medium text-text-base truncate">{displayName || machineName}</div>
      {displayName && (
        <div className="text-[11px] text-text-muted truncate font-mono mt-0.5">{machineName}</div>
      )}
    </>
  );
}
