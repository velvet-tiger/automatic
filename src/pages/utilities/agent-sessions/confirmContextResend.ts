import { uiText } from "../../../lib/i18n";
import { message } from "@tauri-apps/plugin-dialog";
import { confirmsContextResend, stopConfirmingContextResend } from "../../../lib/agentSessions";

const SWITCH_ALWAYS = "Switch, don't ask again";
const CANCEL = "Cancel";

/** What the user is switching. Each needs the whole conversation sent again. */
export type ContextResend = "model" | "agent";

const WORDING: Record<ContextResend, { title: string; button: string; warning: string }> = {
  model: {
    get title() { return uiText("Switch model?"); },
    button: "Switch model",
    warning:
      "The new model has none of this conversation cached, so your next message sends the whole " +
      "conversation to it again. That reply can take longer and use more of your plan.",
  },
  agent: {
    get title() { return uiText("Switch agent?"); },
    button: "Switch agent",
    warning:
      "The other agent has none of this conversation, so your next message sends the whole " +
      "conversation to it as text. That reply can take longer and use more of your plan.",
  },
};

/**
 * Ask before a switch that sends the whole conversation again. Resolves
 * true to go ahead. "Switch, don't ask again" also turns the question off
 * for both kinds of switch on this machine. Once it is off, resolves true
 * without asking.
 */
export async function confirmContextResend(what: ContextResend): Promise<boolean> {
  if (!confirmsContextResend()) return true;
  const wording = WORDING[what];
  let answer: string;
  try {
    answer = await message(wording.warning, {
      title: wording.title,
      kind: "warning",
      buttons: { yes: wording.button, no: SWITCH_ALWAYS, cancel: CANCEL },
    });
  } catch (e: unknown) {
    // Without an answer nothing changes.
    console.warn(`[agent-sessions] could not ask to confirm the ${what} switch`, e);
    return false;
  }
  // A platform may return the role instead of the label.
  if (answer === wording.button || answer === "Yes") return true;
  if (answer === SWITCH_ALWAYS || answer === "No") {
    stopConfirmingContextResend();
    return true;
  }
  return false;
}
