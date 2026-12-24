import { uiText } from "../../../../lib/i18n";
import { Fragment, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openExternalUrl } from "../../../../lib/externalLinks";
import { classifyDocs, noteFileName, resolveProjectDocPath, type DocEntry } from "../../../../lib/contextRail";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { useRail } from "./RailContext";
import { Act, Item, List, Muted, Note, Sub } from "./ui";

/**
 * The project's notes, links and files from `.automatic/docs.json`.
 * docs.json comes from the repository, so it is untrusted. Attach names
 * only the entry: the backend resolves it and attaches a regular file inside
 * the project folder, reached without links. An entry that names a file
 * elsewhere is shown without Attach. A note is read by its file name under
 * `.automatic/docs`, never by its key. Links open in the browser. Read-only:
 * notes are edited in the project.
 */
export function NotesPanel() {
  const rail = useRail();
  const [preview, setPreview] = useState<{ key: string; text: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (rail.docs.status === "loading") return <Muted>{uiText("Loading the notes")}</Muted>;
  if (rail.docs.status === "failed") return <Note tone="error">{uiText("Could not read the notes:")} {rail.docs.error}</Note>;
  const { notes, links, files } = classifyDocs(rail.docs.value);
  if (notes.length + links.length + files.length === 0) {
    return <Muted>{uiText("This project has no notes, links or files yet.")}</Muted>;
  }

  const attach = async (entry: DocEntry) => {
    setError(null);
    try {
      await rail.attachProjectDoc(entry.key);
    } catch (e: unknown) {
      setError(checkErrorText(e));
    }
  };

  /** Attach, or the reason the entry cannot be attached. */
  const attachControl = (entry: DocEntry, label: string) => {
    const resolved = resolveProjectDocPath(rail.directory, entry.path);
    if (!resolved.ok) {
      return (
        <span className="shrink-0 text-[10px] text-warning" title={resolved.reason}>
          {uiText("Not attachable")}
        </span>
      );
    }
    return (
      <Act aria-label={uiText("Attach {0}", label)} title={uiText("Attach {0}", resolved.relative)} onClick={() => void attach(entry)}>
        {uiText("Attach")}
      </Act>
    );
  };

  const togglePreview = async (entry: DocEntry) => {
    if (preview?.key === entry.key) {
      setPreview(null);
      return;
    }
    setError(null);
    const noteName = noteFileName(rail.directory, entry.path);
    if (noteName === null) {
      setError(uiText("The note {0} is not in the project's notes folder, so it is not read.", entry.key));
      return;
    }
    try {
      const text = await invoke<string>("read_doc_note", { name: rail.projectKey, noteName });
      setPreview({ key: entry.key, text });
    } catch (e: unknown) {
      setError(uiText("Could not read the note: {0}", checkErrorText(e)));
    }
  };

  return (
    <>
      {notes.length > 0 && (
        <>
          <Sub>{uiText("Notes")}</Sub>
          <List label={uiText("Notes")}>
            {notes.map((entry) => (
              <Fragment key={entry.key}>
                <Item title={entry.key} detail={entry.summary || undefined}>
                  <Act onClick={() => void togglePreview(entry)} aria-expanded={preview?.key === entry.key}>
                    {preview?.key === entry.key ? uiText("Hide") : uiText("Read")}
                  </Act>
                  {attachControl(entry, entry.key)}
                </Item>
                {preview?.key === entry.key && (
                  <li>
                    <pre className="mx-2 mb-1.5 px-2.5 py-2 max-h-48 overflow-y-auto custom-scrollbar rounded-md bg-bg-base text-[11px] text-text-base whitespace-pre-wrap break-words">
                      {preview.text === "" ? "This note is empty." : preview.text}
                    </pre>
                  </li>
                )}
              </Fragment>
            ))}
          </List>
        </>
      )}
      {links.length > 0 && (
        <>
          <Sub>{uiText("Links")}</Sub>
          <List label={uiText("Links")}>
            {links.map((entry) => (
              <Item key={entry.key} title={entry.summary || entry.key} detail={hostOf(entry.path)}>
                <Act aria-label={uiText("Open {0}", entry.summary || entry.key)} onClick={() => void openExternalUrl(entry.path)}>
                  {uiText("Open")}
                </Act>
              </Item>
            ))}
          </List>
        </>
      )}
      {files.length > 0 && (
        <>
          <Sub>{uiText("Files")}</Sub>
          <List label={uiText("Files")}>
            {files.map((entry) => (
              <Item key={entry.key} title={entry.path} mono detail={fileDetail(rail.directory, entry)}>
                {attachControl(entry, entry.path)}
              </Item>
            ))}
          </List>
        </>
      )}
      {error && <Note tone="error">{error}</Note>}
    </>
  );
}

/** The entry's summary, or why it cannot be attached. */
function fileDetail(directory: string, entry: DocEntry): string | undefined {
  const resolved = resolveProjectDocPath(directory, entry.path);
  if (!resolved.ok) return resolved.reason;
  return entry.summary || undefined;
}

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    // Links are checked when they are added, so a bad one shows as typed.
    return url;
  }
}
