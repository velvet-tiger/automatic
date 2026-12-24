import { uiText } from "../lib/i18n";
import type { ProjectLabel } from "../lib/projectIdentity";

interface ProjectNameLabelProps {
  label: ProjectLabel;
  /** Classes for the outer span, e.g. the text size, weight and `truncate` the name had before. */
  className?: string;
}

/**
 * A project's name, followed by a muted folder hint when another project
 * has the same name (see `projectLabels`), and a muted "Archived" tag for a
 * project archived on this machine. A unique, unarchived name renders as
 * the plain name in one span, exactly as before.
 */
export function ProjectNameLabel({ label, className }: ProjectNameLabelProps) {
  if (label.hint === null && label.archived !== true) {
    return <span className={className}>{label.name}</span>;
  }
  const title = [label.name, label.hint, label.archived ? "Archived" : null].filter(Boolean).join(" · ");
  return (
    <span className={className} title={title}>
      {label.name}
      {label.hint !== null && <span className="font-normal text-text-muted"> · {label.hint}</span>}
      {label.archived && <span className="font-normal text-text-muted/70"> {uiText("· Archived")}</span>}
    </span>
  );
}
