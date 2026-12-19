import { useMemo, useState } from "react";
import DiffBodyView from "../../../utilities/agent-sessions/changes/DiffBodyView";
import { splitPath } from "../../../utilities/agent-sessions/changes/changes";
import { parseGitFileDiff, type GitStatus, type StatusEntry } from "./gitTypes";
import { KIND_CLASS, KIND_LABEL, KIND_LETTER } from "./logic";
import { Box, EmptyLine, ErrorLine, LoadingLine, Pill, SectionHead, type PillTone } from "./parts";
import { useGitRead } from "./useGitRead";

/** Which list a file sits in, and so which diff shows for it. */
export type ChangeSource = "staged" | "unstaged" | "untracked";

export interface ChangeRow {
  entry: StatusEntry;
  source: ChangeSource;
}

export interface ChangeGroup {
  id: "conflicts" | "staged" | "unstaged";
  heading: string;
  rows: ChangeRow[];
}

/**
 * The Changes lists: conflicts, then staged, then not staged with new files
 * last. An empty group is left out. A conflicted file diffs as not staged,
 * which shows its conflict markers.
 */
export function changeGroups(status: GitStatus): ChangeGroup[] {
  const groups: ChangeGroup[] = [
    { id: "conflicts", heading: "Conflicts", rows: status.conflicted.map((entry) => ({ entry, source: "unstaged" as const })) },
    { id: "staged", heading: "Staged", rows: status.staged.map((entry) => ({ entry, source: "staged" as const })) },
    {
      id: "unstaged",
      heading: "Not staged",
      rows: [
        ...status.unstaged.map((entry) => ({ entry, source: "unstaged" as const })),
        ...status.untracked.map((entry) => ({ entry, source: "untracked" as const })),
      ],
    },
  ];
  return groups.filter((g) => g.rows.length > 0);
}

function rowKey(row: ChangeRow): string {
  return `${row.source}:${row.entry.path}`;
}

const SOURCE_PILL: Record<ChangeSource, { tone: PillTone; label: string }> = {
  staged: { tone: "ok", label: "Staged" },
  unstaged: { tone: "warn", label: "Not staged" },
  untracked: { tone: "info", label: "New file" },
};

/**
 * The Changes tab: the working tree's files in lists, and the diff of the
 * chosen one beside them. Read-only.
 */
export default function ChangesTab({ projectKey, status, tick }: { projectKey: string; status: GitStatus; tick: number }) {
  const groups = useMemo(() => changeGroups(status), [status]);
  const rows = groups.flatMap((g) => g.rows);
  const [chosen, setChosen] = useState<string | null>(null);
  // The chosen file, or the first one when the chosen file is gone.
  const selected = rows.find((r) => rowKey(r) === chosen) ?? rows[0] ?? null;

  if (rows.length === 0) {
    return <EmptyLine>No changes. The working tree matches the last commit.</EmptyLine>;
  }
  return (
    <div className="grid grid-cols-[minmax(240px,2fr)_3fr] gap-4 min-h-0 h-full">
      <div className="min-h-0 overflow-y-auto custom-scrollbar pr-1">
        {status.truncated && <p className="mb-2 text-[11px] text-text-muted">Only the first 2,000 files of each list show.</p>}
        {groups.map((group) => (
          <div key={group.id}>
            <SectionHead label={group.heading} note={group.rows.length} />
            <Box>
              <ul aria-label={group.heading}>
                {group.rows.map((row) => (
                  <FileRow key={rowKey(row)} row={row} selected={selected !== null && rowKey(selected) === rowKey(row)} onSelect={() => setChosen(rowKey(row))} />
                ))}
              </ul>
            </Box>
          </div>
        ))}
      </div>
      <div className="min-h-0 flex flex-col">
        {selected !== null && <DiffPane projectKey={projectKey} row={selected} tick={tick} />}
      </div>
    </div>
  );
}

function FileRow({ row, selected, onSelect }: { row: ChangeRow; selected: boolean; onSelect: () => void }) {
  const { folder, name } = splitPath(row.entry.path);
  return (
    <li className="border-b border-border-strong/40 last:border-b-0">
      <button
        type="button"
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        title={row.entry.origPath ? `${row.entry.origPath} → ${row.entry.path}` : row.entry.path}
        className={`w-full flex items-center gap-2 px-3 py-1.5 text-left text-[12px] ${selected ? "bg-bg-sidebar" : "hover:bg-surface-hover"}`}
      >
        <span className={`w-3 shrink-0 font-mono font-semibold ${KIND_CLASS[row.entry.kind]}`} title={KIND_LABEL[row.entry.kind]}>
          {KIND_LETTER[row.entry.kind]}
        </span>
        <span className="min-w-0 flex-1 truncate font-mono">
          <span className="text-text-muted">{folder}</span>
          <span className="text-text-base">{name}</span>
        </span>
      </button>
    </li>
  );
}

function DiffPane({ projectKey, row, tick }: { projectKey: string; row: ChangeRow; tick: number }) {
  const { path } = row.entry;
  const diff = useGitRead("git_file_diff", { project: projectKey, path, source: row.source, hash: null }, parseGitFileDiff, `${projectKey}\n${row.source}\n${path}`, tick);
  const pill = SOURCE_PILL[row.source];
  return (
    <Box className="flex flex-col min-h-0 h-full">
      <div className="flex items-center gap-2 px-3 py-2 border-b border-border-strong/40">
        <span className="min-w-0 truncate font-mono text-[12px] text-text-base">{path}</span>
        <Pill tone={pill.tone}>{row.entry.kind === "conflicted" ? "Conflicted" : pill.label}</Pill>
      </div>
      <div className="flex-1 min-h-0 p-2 flex flex-col">
        {diff.status === "loading" && <LoadingLine>Reading the diff</LoadingLine>}
        {diff.status === "failed" && <ErrorLine>Could not read the diff: {diff.error}</ErrorLine>}
        {diff.status === "loaded" &&
          (diff.value === null ? (
            <EmptyLine>This folder is not in a git repository.</EmptyLine>
          ) : (
            <DiffBodyView path={path} body={diff.value.body} className="flex-1 min-h-0" />
          ))}
      </div>
    </Box>
  );
}
