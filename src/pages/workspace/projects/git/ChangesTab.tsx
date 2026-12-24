import { uiText } from "../../../../lib/i18n";
import { useMemo, useState } from "react";
import DiffBodyView from "../../../utilities/agent-sessions/changes/DiffBodyView";
import { splitPath } from "../../../utilities/agent-sessions/changes/changes";
import { parseGitFileDiff, parseNothing, type GitStatus, type OperationState, type StatusEntry } from "./gitTypes";
import { ConflictActions } from "./OperationViews";
import { KIND_CLASS, KIND_LABEL, KIND_LETTER } from "./logic";
import { Box, EmptyLine, ErrorLine, LoadingLine, Pill, type PillTone } from "./parts";
import { useGitRead } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { ActionButton, ConfirmPanel } from "./writeParts";
import { CommitBox } from "./CommitBox";
import { discardPreview } from "./writeLogic";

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
    { id: "conflicts", heading: uiText("Conflicts"), rows: status.conflicted.map((entry) => ({ entry, source: "unstaged" as const })) },
    { id: "staged", heading: uiText("Staged"), rows: status.staged.map((entry) => ({ entry, source: "staged" as const })) },
    {
      id: "unstaged",
      heading: uiText("Not staged"),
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
  staged: { tone: "ok", get label() { return uiText("Staged"); } },
  unstaged: { tone: "warn", get label() { return uiText("Not staged"); } },
  untracked: { tone: "info", get label() { return uiText("New file"); } },
};

/**
 * The Changes tab: the working tree's files in lists, the diff of the
 * chosen one beside them, and the commit box. Each file can be staged,
 * unstaged or discarded; discard asks first and shows what goes. While a
 * merge, rebase, cherry-pick or revert is in progress (`operation`), each
 * conflicted file offers Keep mine, Keep theirs, Open in editor and Mark
 * resolved.
 */
export default function ChangesTab({ projectKey, status, tick, operation = null }: { projectKey: string; status: GitStatus; tick: number; operation?: OperationState | null }) {
  const write = useGitWrite();
  const groups = useMemo(() => changeGroups(status), [status]);
  const rows = groups.flatMap((g) => g.rows);
  const [chosen, setChosen] = useState<string | null>(null);
  const [discarding, setDiscarding] = useState<string | null>(null);
  // The chosen file, or the first one when the chosen file is gone.
  const selected = rows.find((r) => rowKey(r) === chosen) ?? rows[0] ?? null;
  const discardRow = rows.find((r) => rowKey(r) === discarding) ?? null;

  const stage = (paths: string[] | null) =>
    void write.run(paths === null ? "Staging every change" : `Staging ${paths.join(", ")}`, "git_stage", { paths }, parseNothing);
  const unstage = (paths: string[] | null) =>
    void write.run(paths === null ? "Unstaging every file" : `Unstaging ${paths.join(", ")}`, "git_unstage", { paths }, parseNothing);
  const discard = async (row: ChangeRow) => {
    const result = await write.run(`Discarding ${row.entry.path}`, "git_discard", { path: row.entry.path, untracked: row.source === "untracked" }, parseNothing);
    if (result.ok) setDiscarding(null);
  };

  const commitBox = <CommitBox projectKey={projectKey} status={status} />;
  if (rows.length === 0) {
    return (
      <div className="max-w-xl">
        <EmptyLine>{uiText("No changes. The working tree matches the last commit.")}</EmptyLine>
        {commitBox}
      </div>
    );
  }
  return (
    <div className="grid grid-cols-[minmax(240px,2fr)_3fr] gap-4 min-h-0 h-full">
      <div className="min-h-0 overflow-y-auto custom-scrollbar pr-1">
        {status.truncated && <p className="mb-2 text-[11px] text-text-muted">{uiText("Only the first 2,000 files of each list show.")}</p>}
        {groups.map((group) => (
          <div key={group.id} className="mt-5 first:mt-0">
            <div className="flex items-center gap-2 mb-1.5 min-h-6">
              <span className="text-[10.5px] font-semibold uppercase tracking-wider text-text-muted">{group.heading}</span>
              <span className="text-[11px] text-text-muted tabular-nums">{group.rows.length}</span>
              <span className="flex-1" />
              {group.id === "staged" && (
                <ActionButton onClick={() => unstage(null)}>{uiText("Unstage all")}</ActionButton>
              )}
              {group.id === "unstaged" && (
                <ActionButton
                  onClick={() => stage(null)}
                  disabled={status.conflicted.length > 0}
                  title={status.conflicted.length > 0 ? uiText("Resolve the conflicts first, or stage files one by one") : undefined}
                >
                  {uiText("Stage all")}
                </ActionButton>
              )}
            </div>
            <Box>
              <ul aria-label={group.heading}>
                {group.rows.map((row) => (
                  <FileRow
                    key={rowKey(row)}
                    row={row}
                    group={group.id}
                    selected={selected !== null && rowKey(selected) === rowKey(row)}
                    operation={operation}
                    onSelect={() => setChosen(rowKey(row))}
                    onStage={() => stage([row.entry.path])}
                    onUnstage={() => unstage(row.entry.origPath === null ? [row.entry.path] : [row.entry.path, row.entry.origPath])}
                    onDiscard={() => {
                      setChosen(rowKey(row));
                      setDiscarding(rowKey(row));
                    }}
                  />
                ))}
              </ul>
            </Box>
          </div>
        ))}
        {commitBox}
      </div>
      <div className="min-h-0 flex flex-col gap-2">
        {discardRow !== null && (
          <DiscardConfirm projectKey={projectKey} row={discardRow} tick={tick} onConfirm={() => void discard(discardRow)} onCancel={() => setDiscarding(null)} />
        )}
        {selected !== null && <DiffPane projectKey={projectKey} row={selected} tick={tick} />}
      </div>
    </div>
  );
}

function FileRow({
  row,
  group,
  selected,
  operation,
  onSelect,
  onStage,
  onUnstage,
  onDiscard,
}: {
  row: ChangeRow;
  group: ChangeGroup["id"];
  selected: boolean;
  operation: OperationState | null;
  onSelect: () => void;
  onStage: () => void;
  onUnstage: () => void;
  onDiscard: () => void;
}) {
  const { folder, name } = splitPath(row.entry.path);
  const conflict = group === "conflicts" ? (operation?.conflicts.find((c) => c.path === row.entry.path) ?? null) : null;
  return (
    <li className={`group flex items-center flex-wrap gap-1 pr-2 border-b border-border-strong/40 last:border-b-0 ${selected ? "bg-brand/10" : "hover:bg-surface-hover/60"}`}>
      <button
        type="button"
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        title={row.entry.origPath ? `${row.entry.origPath} → ${row.entry.path}` : row.entry.path}
        className="min-w-0 flex-1 flex items-center gap-2 px-3 py-1.5 text-left text-[12px]"
      >
        <span className={`w-3 shrink-0 font-mono font-semibold ${KIND_CLASS[row.entry.kind]}`} title={KIND_LABEL[row.entry.kind]}>
          {KIND_LETTER[row.entry.kind]}
        </span>
        <span className="min-w-0 flex-1 truncate font-mono">
          <span className="text-text-muted">{folder}</span>
          <span className="text-text-base">{name}</span>
        </span>
      </button>
      {conflict !== null && operation !== null && <ConflictActions state={operation} file={conflict} />}
      {(group === "staged" || group === "unstaged") && (
        // Row actions show on hover, keyboard focus or selection, so a long
        // list reads as a list of files, not a wall of buttons.
        <span className={`flex items-center gap-1 ${selected ? "opacity-100" : "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100"}`}>
          {group === "staged" && (
            <ActionButton onClick={onUnstage} label={uiText("Unstage {0}", row.entry.path)}>
              {uiText("Unstage")}
            </ActionButton>
          )}
          {group === "unstaged" && (
            <>
              <ActionButton onClick={onStage} label={uiText("Stage {0}", row.entry.path)}>
                {uiText("Stage")}
              </ActionButton>
              <ActionButton onClick={onDiscard} tone="danger" label={uiText("Discard {0}", row.entry.path)} title={uiText("Asks first and shows what you will lose")}>
                {uiText("Discard")}
              </ActionButton>
            </>
          )}
        </span>
      )}
    </li>
  );
}

/** The question before a discard, with the lines that will be lost. */
function DiscardConfirm({ projectKey, row, tick, onConfirm, onCancel }: { projectKey: string; row: ChangeRow; tick: number; onConfirm: () => void; onCancel: () => void }) {
  const { path } = row.entry;
  const diff = useGitRead("git_file_diff", { project: projectKey, path, source: row.source, hash: null }, parseGitFileDiff, `${projectKey}\n${row.source}\n${path}`, tick);
  const untracked = row.source === "untracked";
  const preview = diff.status === "loaded" && diff.value !== null ? discardPreview(diff.value.body) : null;
  return (
    <Box>
      <ConfirmPanel
        label={uiText("Discard {0}", path)}
        confirm={untracked ? "Delete file" : "Discard changes"}
        onConfirm={onConfirm}
        onCancel={onCancel}
      >
        <p className="text-text-base">
          {untracked ? (
            <>
              {uiText("Delete")} <span className="font-mono">{path}</span>{uiText("? It is not in git, so it cannot be brought back.")}
            </>
          ) : (
            <>
              {uiText("Discard the changes to")} <span className="font-mono">{path}</span> {uiText("that are not staged? They cannot be brought back.")}
            </>
          )}
        </p>
        {diff.status === "loading" && <LoadingLine>{uiText("Reading what you will lose")}</LoadingLine>}
        {diff.status === "failed" && <ErrorLine>{uiText("Could not read what you will lose:")} {diff.error}</ErrorLine>}
        {preview !== null && <DiscardLines preview={preview} untracked={untracked} />}
      </ConfirmPanel>
    </Box>
  );
}

function DiscardLines({ preview, untracked }: { preview: ReturnType<typeof discardPreview>; untracked: boolean }) {
  if (preview.noLines) return <p className="text-[11px] text-text-muted">{uiText("The file is binary or too large to show its lines.")}</p>;
  if (preview.lostCount === 0) {
    return <p className="text-[11px] text-text-muted">{preview.restoredCount > 0 ? uiText("No lines are lost. {0} removed lines come back.", preview.restoredCount) : uiText("No lines are lost.")}</p>;
  }
  const more = preview.lostCount - preview.lost.length;
  return (
    <div>
      <p className="text-[11px] text-text-muted">
        {preview.lostCount === 1 ? uiText("1 line") : uiText("{0} lines", preview.lostCount)} {uiText("will be lost")}
        {!untracked && preview.restoredCount > 0 ? uiText(", and {0} removed lines come back", preview.restoredCount) : ""}:
      </p>
      <pre aria-label={uiText("Lines you will lose")} className="mt-1 max-h-48 overflow-auto custom-scrollbar rounded bg-danger/10 px-2 py-1 font-mono text-[11px] text-text-base">
        {preview.lost.join("\n")}
      </pre>
      {more > 0 && <p className="text-[11px] text-text-muted">{uiText("and")} {more} {uiText("more.")}</p>}
    </div>
  );
}

function DiffPane({ projectKey, row, tick }: { projectKey: string; row: ChangeRow; tick: number }) {
  const { path } = row.entry;
  const diff = useGitRead("git_file_diff", { project: projectKey, path, source: row.source, hash: null }, parseGitFileDiff, `${projectKey}\n${row.source}\n${path}`, tick);
  const pill = SOURCE_PILL[row.source];
  return (
    <Box className="flex flex-col min-h-0 flex-1">
      <div className="flex items-center gap-2 px-3 py-2 border-b border-border-strong/40">
        <span className="min-w-0 truncate font-mono text-[12px] text-text-base">{path}</span>
        <Pill tone={pill.tone}>{row.entry.kind === "conflicted" ? uiText("Conflicted") : pill.label}</Pill>
      </div>
      <div className="flex-1 min-h-0 p-2 flex flex-col">
        {diff.status === "loading" && <LoadingLine>{uiText("Reading the diff")}</LoadingLine>}
        {diff.status === "failed" && <ErrorLine>{uiText("Could not read the diff:")} {diff.error}</ErrorLine>}
        {diff.status === "loaded" &&
          (diff.value === null ? (
            <EmptyLine>{uiText("This folder is not in a git repository.")}</EmptyLine>
          ) : (
            <DiffBodyView path={path} body={diff.value.body} className="flex-1 min-h-0" />
          ))}
      </div>
    </Box>
  );
}
