import { uiText } from "../lib/i18n";
import { createContext, useCallback, useContext, useEffect, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { Copy } from "lucide-react";
import { lineLabel, type FileReference } from "../lib/fileRefs";
import type { EditorInfo } from "../lib/useInstalledEditors";
import { EditorIcon } from "../pages/workspace/projects/EditorIcon";
import ContextMenu, { CONTEXT_MENU_SEPARATOR, type ContextMenuEntry } from "./ContextMenu";
import { FileTypeIcon } from "./FileTypeIcon";

/**
 * What a file chip can do with its file. A screen that provides this makes
 * its chips clickable. Each action returns why it failed, or null once it
 * worked, so the chip can tell the user.
 */
export interface FileRefActions {
  /** Installed editors for the right-click menu. */
  editors: EditorInfo[];
  /** Editor icons as data URIs, by editor id. */
  iconPaths: Record<string, string>;
  /** Show the file in the file manager, selected. Never opens it. */
  reveal: (ref: FileReference) => Promise<string | null>;
  /** Open the file in an editor, at the chip's line when it has one. */
  openInEditor: (ref: FileReference, editorId: string) => Promise<string | null>;
  /** Copy the file's absolute path. Called inside the click, so the copy can start while the user gesture lasts. */
  copyPath: (ref: FileReference) => Promise<string | null>;
}

/** The chips' actions for one screen. Without a provider, chips do nothing. */
export const FileRefActionsContext = createContext<FileRefActions | null>(null);

/** How long a chip shows why an action failed, in milliseconds. */
const ERROR_SHOWN_MS = 6000;

/**
 * A file chip: the file-type icon, the file name in the link colour, then
 * ` · L42` when the reference has a line. Hovering shows the full path and
 * line. Inside a `FileRefActionsContext`, clicking shows the file in the
 * file manager. Right-clicking, the menu key or Shift+F10 offers editors and
 * Copy path. Elsewhere, clicking does nothing.
 */
export function FileRef({ fileRef }: { fileRef: FileReference }) {
  const actions = useContext(FileRefActionsContext);
  const lines = lineLabel(fileRef);
  const title = fileRef.line === undefined
    ? fileRef.path
    : `${fileRef.path}:${fileRef.endLine === undefined ? fileRef.line : `${fileRef.line}-${fileRef.endLine}`}`;
  const content = (
    <>
      <FileTypeIcon fileName={fileRef.name} />
      <span className="ml-1">{lines === null ? fileRef.name : `${fileRef.name} · ${lines}`}</span>
    </>
  );
  if (actions === null) {
    return <span title={title} className="whitespace-nowrap text-brand">{content}</span>;
  }
  return <ActionableFileRef fileRef={fileRef} actions={actions} title={title}>{content}</ActionableFileRef>;
}

/** A chip that reveals its file on click and opens a menu on right-click. */
function ActionableFileRef({ fileRef, actions, title, children }: {
  fileRef: FileReference;
  actions: FileRefActions;
  title: string;
  children: ReactNode;
}) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);

  useEffect(() => {
    if (error === null) return;
    const timer = setTimeout(() => setError(null), ERROR_SHOWN_MS);
    return () => clearTimeout(timer);
  }, [error]);

  const run = (action: Promise<string | null>) => {
    setError(null);
    void action.then(setError);
  };

  const openMenu = (event: MouseEvent) => {
    event.preventDefault();
    setMenu({ x: event.clientX, y: event.clientY });
  };

  // The menu key and Shift+F10 open the menu under the chip, for the keyboard.
  const openMenuFromKey = (event: KeyboardEvent<HTMLButtonElement>) => {
    const opensMenu = event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
    if (!opensMenu) return;
    event.preventDefault();
    const rect = event.currentTarget.getBoundingClientRect();
    setMenu({ x: rect.left, y: rect.bottom });
  };

  const items: ContextMenuEntry[] = [
    ...actions.editors.map((editor) => ({
      label: editor.label,
      icon: <EditorIcon id={editor.id} iconPath={actions.iconPaths[editor.id]} />,
      onSelect: () => {
        closeMenu();
        run(actions.openInEditor(fileRef, editor.id));
      },
    })),
    ...(actions.editors.length > 0 ? [CONTEXT_MENU_SEPARATOR] : []),
    {
      label: uiText("Copy path"),
      icon: <Copy size={13} className="text-text-muted" />,
      onSelect: () => {
        closeMenu();
        run(actions.copyPath(fileRef));
      },
    },
  ];

  return (
    <>
      <button
        type="button"
        title={title}
        onClick={() => run(actions.reveal(fileRef))}
        onContextMenu={openMenu}
        onKeyDown={openMenuFromKey}
        className="whitespace-nowrap text-brand cursor-pointer hover:underline"
      >
        {children}
      </button>
      {error !== null && <span role="alert" className="ml-1.5 text-[11px] text-danger">{error}</span>}
      {menu && <ContextMenu x={menu.x} y={menu.y} label={uiText("File actions")} items={items} onClose={closeMenu} />}
    </>
  );
}
