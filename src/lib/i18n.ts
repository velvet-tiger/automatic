import { useSyncExternalStore } from "react";
import chinese from "./zh-CN.json";

type Language = "en" | "zh-CN";
const storageKey = "automatic.language";

export function initialLanguage(): Language {
  try {
    const saved = localStorage.getItem(storageKey);
    if (saved === "en" || saved === "zh-CN") return saved;
  } catch { /* Storage may be unavailable. */ }
  return /^zh(?:-|$)/i.test(navigator.language) ? "zh-CN" : "en";
}

let language = initialLanguage();
if (typeof document !== "undefined") document.documentElement.lang = language;
const listeners = new Set<() => void>();

export function setLanguage(next: Language) {
  language = next;
  document.documentElement.lang = language;
  try {
    localStorage.setItem(storageKey, language);
  } catch { /* Keep the choice for this session. */ }
  listeners.forEach((notify) => notify());
}

function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => listeners.delete(notify);
}

export function useLanguage() {
  return useSyncExternalStore(subscribe, () => language);
}

export function uiText(english: string, ...values: unknown[]): string {
  const text = language === "zh-CN" && Object.prototype.hasOwnProperty.call(chinese, english)
    ? chinese[english as keyof typeof chinese]
    : english;
  return values.length ? text.replace(/\{(\d+)\}/g, (_, i) => String(values[i])) : text;
}
