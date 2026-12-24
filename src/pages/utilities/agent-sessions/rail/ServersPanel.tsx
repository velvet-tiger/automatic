import { uiText } from "../../../../lib/i18n";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openExternalUrl } from "../../../../lib/externalLinks";
import { logLinesBlock, LOG_LINES_TO_ADD, serverFailed } from "../../../../lib/contextRail";
import {
  formatServerUrlLabel,
  serverDisplayName,
  type DevServerStatus,
  type LogLine,
} from "../../../../plugins/dev-servers/types";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { useRail } from "./RailContext";
import { Act, Dot, Item, List, Muted, Note } from "./ui";

/** Lines of a failed server's log shown in the panel. */
const SHOWN_LOG_LINES = 6;

/**
 * The project's dev servers, with start, stop, restart and open. A failed
 * server shows its last log lines, and can add the last 50 to the message
 * box as a code block. Logs live in memory, so they are pasted, not attached.
 */
export function ServersPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (rail.servers.status === "loading") return <Muted>{uiText("Loading the dev servers")}</Muted>;
  if (rail.servers.status === "failed") return <Note tone="error">{uiText("Could not read the dev servers:")} {rail.servers.error}</Note>;

  const run = async (status: DevServerStatus, steps: ("stop" | "start")[]) => {
    setBusy(status.id);
    setError(null);
    try {
      for (const step of steps) {
        if (step === "stop") await invoke("stop_dev_server", { id: status.id });
        else await invoke("start_dev_server", { project: rail.projectKey, id: status.id });
      }
      await rail.reloadServers();
    } catch (e: unknown) {
      setError(uiText("Could not {0} {1}: {2}", steps.length > 1 ? "restart" : steps[0], serverDisplayName(status), checkErrorText(e)));
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <List label={uiText("Dev servers")}>
        {rail.servers.value.map((status) => {
          const failed = serverFailed(status);
          const url = status.urls?.[0] ?? (status.port ? `http://localhost:${status.port}` : null);
          const name = serverDisplayName(status);
          return (
            <li key={status.id}>
              <ul>
                <Item title={<span className="flex items-center gap-2"><Dot tone={failed ? "bad" : status.running ? "good" : "idle"} />{name}</span>} detail={serverDetail(status, url)}>
                  {status.running && url && (
                    <Act aria-label={uiText("Open {0}", name)} onClick={() => void openExternalUrl(url)}>{uiText("Open")}</Act>
                  )}
                  {status.running ? (
                    <>
                      <Act aria-label={uiText("Restart {0}", name)} disabled={busy !== null} onClick={() => void run(status, ["stop", "start"])}>{uiText("Restart")}</Act>
                      <Act aria-label={uiText("Stop {0}", name)} disabled={busy !== null} onClick={() => void run(status, ["stop"])}>{uiText("Stop")}</Act>
                    </>
                  ) : (
                    <Act aria-label={uiText("Start {0}", name)} disabled={busy !== null} onClick={() => void run(status, ["start"])}>{uiText("Start")}</Act>
                  )}
                </Item>
                {failed && <FailedLog status={status} name={name} onDone={onDone} />}
              </ul>
            </li>
          );
        })}
      </List>
      {rail.servers.error && (
        <Note tone="error">{uiText("Could not read the dev servers just now:")} {rail.servers.error}{uiText(". The list shows the last reading.")}</Note>
      )}
      {error && <Note tone="error">{error}</Note>}
    </>
  );
}

/** The muted line under a server: its URL, its crash line, or how it stopped. */
function serverDetail(status: DevServerStatus, url: string | null): string {
  if (status.running && status.last_error) return status.last_error;
  if (status.running) return url ? formatServerUrlLabel(url) : "Running";
  if (status.exit_code !== undefined && status.exit_code !== null) return `Exited with code ${status.exit_code}`;
  return "Stopped";
}

/** The tail of a failed server's log, read once when it shows. */
function FailedLog({ status, name, onDone }: { status: DevServerStatus; name: string; onDone?: () => void }) {
  const rail = useRail();
  const [lines, setLines] = useState<LogLine[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    invoke<LogLine[]>("get_dev_server_log", { id: status.id })
      .then((log) => {
        if (current) setLines(log);
      })
      .catch((e: unknown) => {
        if (current) setError(checkErrorText(e));
      });
    return () => {
      current = false;
    };
  }, [status.id, status.exit_code, status.last_error]);

  if (error) return <li><Note tone="error">{uiText("Could not read the log:")} {error}</Note></li>;
  if (lines === null || lines.length === 0) return null;
  return (
    <li>
      <pre
        aria-label={uiText("Last log lines of {0}", name)}
        className="mx-2 my-1 px-2.5 py-2 rounded-md bg-bg-base font-mono text-[10.5px] leading-relaxed text-text-base whitespace-pre overflow-x-auto custom-scrollbar"
      >
        {lines.slice(-SHOWN_LOG_LINES).map((line, i) => (
          <span key={i} className={line.stream === "stderr" ? "block text-danger" : "block"}>
            {line.text}
          </span>
        ))}
      </pre>
      <div className="px-2 pb-1.5">
        <Act
          onClick={() => {
            rail.insert(logLinesBlock(name, lines.map((l) => l.text)));
            onDone?.();
          }}
        >
          {uiText("Add last")} {LOG_LINES_TO_ADD} {uiText("log lines")}
        </Act>
      </div>
    </li>
  );
}
