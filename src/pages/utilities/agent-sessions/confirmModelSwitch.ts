import { message } from "@tauri-apps/plugin-dialog";
import { confirmsModelSwitch, stopConfirmingModelSwitch } from "../../../lib/agentSessions";

const SWITCH = "Switch model";
const SWITCH_ALWAYS = "Switch, don't ask again";
const CANCEL = "Cancel";

const WARNING =
  "The new model has none of this conversation cached, so your next message sends the whole " +
  "conversation to it again. That reply can take longer and use more of your plan.";

/**
 * Ask before a running session changes model. Resolves true to go ahead.
 * "Switch, don't ask again" also turns the question off on this machine.
 * Once it is off, resolves true without asking.
 */
export async function confirmModelSwitch(): Promise<boolean> {
  if (!confirmsModelSwitch()) return true;
  let answer: string;
  try {
    answer = await message(WARNING, {
      title: "Switch model?",
      kind: "warning",
      buttons: { yes: SWITCH, no: SWITCH_ALWAYS, cancel: CANCEL },
    });
  } catch (e: unknown) {
    // Without an answer the model stays as it is.
    console.warn("[agent-sessions] could not ask to confirm the model switch", e);
    return false;
  }
  // A platform may return the role instead of the label.
  if (answer === SWITCH || answer === "Yes") return true;
  if (answer === SWITCH_ALWAYS || answer === "No") {
    stopConfirmingModelSwitch();
    return true;
  }
  return false;
}
