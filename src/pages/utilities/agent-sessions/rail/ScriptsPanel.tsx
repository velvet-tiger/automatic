import { useState, type ReactNode } from "react";
import { useOptionalTerminal } from "../../../../components/terminal/TerminalContext";
import { groupScripts, scriptInstruction, scriptKey, type ScriptEntry } from "../../../../plugins/scripts/types";
import { useRunScript } from "../../../../plugins/scripts/useRunScript";
import { useRail } from "./RailContext";
import { Act, Item, List, Muted, Note, Sub } from "./ui";

/**
 * The project's scripts, read in the session's own folder, so a worktree
 * session lists and runs its worktree's. Run opens a terminal tab. "Add to
 * message" asks the agent to run it instead, and sends nothing.
 */
export function ScriptsPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const terminal = useOptionalTerminal();
  const startScript = useRunScript(rail.projectKey, rail.worktree?.folder ?? null, terminal?.runScript ?? null);
  const [error, setError] = useState<string | null>(null);

  if (rail.scripts.status === "loading") return <Muted>Loading the scripts</Muted>;
  if (rail.scripts.status === "failed") return <Note tone="error">Could not read the scripts: {rail.scripts.error}</Note>;

  const run = async (script: ScriptEntry) => {
    const result = await startScript(script);
    if (result === "ignored") return;
    if (result === "started") onDone?.();
    setError(result === "started" ? null : `Could not run ${script.name}: ${result.problem}`);
  };

  const { scripts, problems } = rail.scripts.value;
  return (
    <>
      {scripts.length === 0 && <Muted>This project has no scripts. Add one in the project's Scripts area.</Muted>}
      {groupScripts(scripts).map((group) => (
        <div key={group.title}>
          <Sub>{group.title}</Sub>
          <List label={group.title}>
            {group.scripts.map((script) => (
              <Item key={scriptKey(script)} title={<Full>{script.name}</Full>} detail={scriptDetail(script)}>
                <Act
                  aria-label={`Add ${script.name} to message`}
                  onClick={() => {
                    rail.insert(scriptInstruction(script));
                    onDone?.();
                  }}
                >
                  Add to message
                </Act>
                {terminal !== null && <Act aria-label={`Run ${script.name}`} onClick={() => void run(script)}>Run</Act>}
              </Item>
            ))}
          </List>
        </div>
      ))}
      {problems.map((problem) => <Note key={problem} tone="warn">{problem}</Note>)}
      {rail.scripts.error && (
        <Note tone="error">Could not read the scripts just now: {rail.scripts.error}. The list shows the last reading.</Note>
      )}
      {error && <Note tone="error">{error}</Note>}
    </>
  );
}

/** Text a narrow row can cut, whole in its tooltip. */
function Full({ children }: { children: string }) {
  return <span title={children}>{children}</span>;
}

/** The muted line under a script: its command unless that is its name, and its folder. */
function scriptDetail(script: ScriptEntry): ReactNode {
  const command = script.name === script.command ? "" : script.command;
  const where = script.subdirectory === "" ? "" : `in ${script.subdirectory}`;
  const text = [command, where].filter((part) => part !== "").join(" ");
  return text === "" ? undefined : <Full>{text}</Full>;
}
