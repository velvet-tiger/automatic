import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { Brain, MessageSquarePlus, Quote } from "lucide-react";

/** Marks an assistant reply in the conversation. Only text selected inside one offers the menu. */
export const ASSISTANT_REPLY_ATTR = "data-assistant-reply";

/** The gap the menu keeps from the selection and from its container's edges, in pixels. */
const MENU_GAP = 8;

/** The selection's edges, in pixels from the container's top-left corner. */
interface SelectionEdges {
  left: number;
  top: number;
  bottom: number;
}

/**
 * Where a menu of size `menu` goes inside `container`. It opens above the
 * selection, or below it when there is no room above. When neither side has
 * room, such as a selection taller than the container, it sits at the top.
 * It moves left only as far as it must to stay inside. Pure.
 */
function placeSelectionMenu(
  selection: SelectionEdges,
  menu: { width: number; height: number },
  container: { width: number; height: number },
): { left: number; top: number } {
  const left = Math.max(MENU_GAP, Math.min(selection.left, container.width - menu.width - MENU_GAP));
  const above = selection.top - menu.height - MENU_GAP;
  const below = selection.bottom + MENU_GAP;
  if (above >= MENU_GAP) return { left, top: Math.min(above, container.height - menu.height - MENU_GAP) };
  const fitsBelow = below + menu.height + MENU_GAP <= container.height;
  return { left, top: fitsBelow ? Math.max(MENU_GAP, below) : MENU_GAP };
}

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
  const [menu, setMenu] = useState<{ text: string; selection: SelectionEdges } | null>(null);
  const [position, setPosition] = useState({ left: MENU_GAP, top: MENU_GAP });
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
      setMenu({
        text,
        selection: { left: rect.left - base.left, top: rect.top - base.top, bottom: rect.bottom - base.top },
      });
    };
    area.addEventListener("mouseup", onMouseUp);
    return () => area.removeEventListener("mouseup", onMouseUp);
  }, [container, conversation, blockAttr]);

  // Placed before the browser paints, because the menu's size depends on
  // which items it shows.
  useLayoutEffect(() => {
    const element = menuRef.current;
    const box = container.current;
    if (!menu || !element || !box) return;
    setPosition(placeSelectionMenu(menu.selection, element.getBoundingClientRect(), box.getBoundingClientRect()));
  }, [menu, container]);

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
    "flex items-center gap-1.5 whitespace-nowrap px-2.5 py-1 rounded-[5px] text-[12px] text-text-base hover:bg-surface-hover transition-colors";
  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label="Selected text"
      style={position}
      className="absolute z-40 flex flex-wrap w-max max-w-[calc(100%-16px)] gap-0.5 p-0.5 rounded-lg bg-bg-sidebar border border-border-strong/40 shadow-lg"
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
          <Brain size={12} className="shrink-0" aria-hidden="true" />
          Save as memory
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
          <Quote size={12} className="shrink-0" aria-hidden="true" />
          Quote in message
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
          <MessageSquarePlus size={12} className="shrink-0" aria-hidden="true" />
          Open in new session
        </button>
      )}
    </div>
  );
}
