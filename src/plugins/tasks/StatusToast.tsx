import { useEffect, useState } from "react";
import { closeStatusMessage, undoChange, useStatusMessages, type StatusMessage } from "./statusChanges";
import { TaskLinkToast, Toast, UNDO_MS } from "./TaskLinkToast";

/** What the last change of a task's status by hand came to, with Undo. It closes by itself, except a failure and while the pointer or the focus is on it. */
function StatusToast({ message }: { message: StatusMessage }) {
  const { taskId, text, failed, undo } = message;
  const [held, setHeld] = useState(false);
  const closes = !failed && !held;
  useEffect(() => {
    if (!closes) return;
    const timer = setTimeout(() => closeStatusMessage(taskId), UNDO_MS);
    return () => clearTimeout(timer);
  }, [closes, message, taskId]);
  return (
    <Toast
      text={text}
      failed={failed}
      onHold={setHeld}
      onDismiss={() => closeStatusMessage(taskId)}
      action={undo === null ? null : { label: failed ? "Try again" : "Undo", busy: false, run: () => void undoChange(undo) }}
    />
  );
}

/** The messages of the task screens, one under the other. They show on every page, because a change can end after its own screen closed. */
export function TaskToasts() {
  const messages = useStatusMessages();
  return (
    <div className="pointer-events-none fixed right-5 top-[100px] z-[900] flex flex-col items-end gap-2">
      <TaskLinkToast />
      {messages.map((message) => (
        <StatusToast key={message.taskId} message={message} />
      ))}
    </div>
  );
}
