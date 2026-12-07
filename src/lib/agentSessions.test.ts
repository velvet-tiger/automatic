import { describe, expect, it } from "vitest";
import { answerableOptions, applyEvent, EMPTY_SESSION, withUserPrompt, type SessionEvent, type SessionView } from "./agentSessions";

function replay(events: SessionEvent[], start: SessionView = EMPTY_SESSION): SessionView {
  return events.reduce(applyEvent, start);
}

describe("applyEvent", () => {
  it("joins streamed chunks into one reply and keeps thoughts apart", () => {
    const view = replay(
      [
        { type: "turnStarted" },
        { type: "thoughtChunk", text: "Look" },
        { type: "thoughtChunk", text: "ing" },
        { type: "messageChunk", text: "PELI" },
        { type: "messageChunk", text: "CAN" },
        { type: "turnEnded", stop: "completed", message: null },
      ],
      withUserPrompt(EMPTY_SESSION, "codeword?"),
    );
    expect(view.entries).toEqual([
      { kind: "user", text: "codeword?" },
      { kind: "thought", text: "Looking" },
      { kind: "assistant", text: "PELICAN" },
    ]);
    expect(view.turnActive).toBe(false);
  });

  it("tracks a tool call through a permission round trip", () => {
    const options = [{ id: "allow", label: "Allow", allows: true }];
    const asking = replay([
      { type: "turnStarted" },
      { type: "toolCall", toolCallId: "t1", name: "Bash", title: "touch spike.txt" },
      { type: "permissionRequested", requestId: "p1", title: "Run?", detail: "touch spike.txt", reason: null, options, complete: true },
    ]);
    expect(asking.permissions).toHaveLength(1);
    expect(asking.entries[0]).toMatchObject({ kind: "tool", status: "running" });

    const done = replay(
      [
        { type: "permissionResolved", requestId: "p1" },
        { type: "toolCallUpdate", toolCallId: "t1", status: "completed", output: "exit code 0" },
      ],
      asking,
    );
    expect(done.permissions).toEqual([]);
    expect(done.entries[0]).toMatchObject({ kind: "tool", status: "completed", output: "exit code 0" });
  });

  it("notes a cancelled turn and an exit, and drops open permissions on exit", () => {
    const options = [{ id: "allow", label: "Allow", allows: true }];
    const view = replay([
      { type: "turnStarted" },
      { type: "turnEnded", stop: "cancelled", message: null },
      { type: "permissionRequested", requestId: "p1", title: "Run?", detail: "", reason: null, options, complete: true },
      { type: "exited", code: 0 },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? e.text : e.kind))).toEqual([
      "Stopped.",
      "The session has ended.",
    ]);
    expect(view.permissions).toEqual([]);
    expect(view.exited).toBe(true);
  });
});

describe("answerableOptions", () => {
  it("offers only refusing options when the action was cut short", () => {
    const options = [
      { id: "allow", label: "Allow", allows: true },
      { id: "deny", label: "Deny", allows: false },
    ];
    const base = { requestId: "p", title: "T", detail: "D", reason: null, options };
    expect(answerableOptions({ ...base, complete: true }).map((o) => o.id)).toEqual(["allow", "deny"]);
    expect(answerableOptions({ ...base, complete: false }).map((o) => o.id)).toEqual(["deny"]);
  });
});
