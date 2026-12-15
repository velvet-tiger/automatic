/**
 * Copy text that is still being worked out, such as a path the backend
 * resolves. The copy starts at once, inside the caller's click, because a
 * web view can refuse clipboard writes made after the user gesture ends.
 * Where `ClipboardItem` is missing, it waits for the text and uses
 * `writeText`. Rejects with the text's own error when the text fails.
 */
export function copyPendingText(text: Promise<string>): Promise<void> {
  if (typeof ClipboardItem !== "undefined" && typeof navigator.clipboard.write === "function") {
    const item = new ClipboardItem({
      "text/plain": text.then((value) => new Blob([value], { type: "text/plain" })),
    });
    // A failed write reports why the text failed, when it did, since that
    // is the cause the user can act on.
    return navigator.clipboard.write([item]).catch((err: unknown) => text.then(() => Promise.reject(err)));
  }
  return text.then((value) => navigator.clipboard.writeText(value));
}
