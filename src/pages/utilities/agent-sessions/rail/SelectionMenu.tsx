import { uiText } from "../../../../lib/i18n";
import { useEffect, useRef, useState, type RefObject } from "react";
import { Brain, MessageSquarePlus, Quote } from "lucide-react";

/** Marks an assistant reply in the conversation. Only text selected inside one offers the menu. */
export const ASSISTANT_REPLY_ATTR = "data-assistant-reply";

/** Height of the menu plus a gap, so it sits above the selection. */
const MENU_OFFSET = 40;

/**
 * The selected text when the whole selection sits inside one element marked
 * with `blockAttr` (an assistant reply by default), else null.
 */
export function selectedReplyText(selection: Selection | null, blockAttr: string = ASSISTANT_REPLY_ATTR): string | null {
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const text = selection.toString().trim();
  if (text === "") return null;
  const replyOf = (node: Node | null) =>
    (node instanceof Element ? node : node?.parentElement ?? null)?.closest(`[${blockAttr}]`) ?? null;
  const start = replyOf(selection.anchorNode);
  return start !== null && start === replyOf(selection.focusNode) ? text : null;
}

/**
 * A small menu over text the user selects in an agent reply: "Save as
 * memory" (when the session has a project), "Quote in message" and "Open
 * in new session" (when the project can take a new session). It closes on
 * a press elsewhere or Escape. `container` is the positioned
 * element the menu is placed in; `conversation` is where selections count.
 * `blockAttr` marks the elements whose text offers the menu. It defaults to
 * an assistant reply; other screens pass their own marker. `onQuote` null
 * hides "Quote in message".
 */
export function SelectionMenu({
  container,
  conversation,
  onSave,
  onQuote,
  onNewSession = null,
  blockAttr = ASSISTANT_REPLY_ATTR,
}: {
  container: RefObject<HTMLElement | null>;
  conversation: RefObject<HTMLElement | null>;
  /** Null when the session has no project to save memories in. */
  onSave: ((text: string) => void) | null;
  onQuote: ((text: string) => void) | null;
  /** Start a new session with the text as its message. Null hides the item. */
  onNewSession?: ((text: string) => void) | null;
  blockAttr?: string;
}) {
  const [menu, setMenu] = useState<{ text: string; left: number; top: number } | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const area = conversation.current;
    if (!area) return;
    const onMouseUp = () => {
      const selection = window.getSelection();
      const text = selectedReplyText(selection, blockAttr);
      const box = container.current;
      if (text === null || !selection || !box) {
        setMenu(null);
        return;
      }
      const rect = selection.getRangeAt(0).getBoundingClientRect();
      const base = box.getBoundingClientRect();
      setMenu({ text, left: Math.max(8, rect.left - base.left), top: Math.max(8, rect.top - base.top - MENU_OFFSET) });
    };
    area.addEventListener("mouseup", onMouseUp);
    return () => area.removeEventListener("mouseup", onMouseUp);
  }, [container, conversation, blockAttr]);

  useEffect(() => {
    if (!menu) return;
    const onMouseDown = (e: MouseEvent) => {
      if (menuRef.current && e.target instanceof Node && !menuRef.current.contains(e.target)) setMenu(null);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenu(null);
    };
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [menu]);

  if (!menu || (!onSave && !onQuote && !onNewSession)) return null;
  const itemClass =
    "flex items-center gap-1.5 px-2.5 py-1 rounded-[5px] text-[12px] text-text-base hover:bg-surface-hover transition-colors";
  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label={uiText("Selected text")}
      style={{ left: menu.left, top: menu.top }}
      className="absolute z-40 flex gap-0.5 p-0.5 rounded-lg bg-bg-sidebar border border-border-strong/40 shadow-lg"
    >
      {onSave && (
        <button
          type="button"
          role="menuitem"
          className={itemClass}
          onClick={() => {
            onSave(menu.text);
            setMenu(null);
          }}
        >
          <Brain size={12} aria-hidden="true" />
          {uiText("Save as memory")}
        </button>
      )}
      {onQuote && (
        <button
          type="button"
          role="menuitem"
          className={itemClass}
          onClick={() => {
            onQuote(menu.text);
            setMenu(null);
          }}
        >
          <Quote size={12} aria-hidden="true" />
          {uiText("Quote in message")}
        </button>
      )}
      {onNewSession && (
        <button
          type="button"
          role="menuitem"
          className={itemClass}
          onClick={() => {
            onNewSession(menu.text);
            setMenu(null);
          }}
        >
          <MessageSquarePlus size={12} aria-hidden="true" />
          {uiText("Open in new session")}
        </button>
      )}
    </div>
  );
}
