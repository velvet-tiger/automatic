/** A sent message's attached files: image previews and the download button. */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import Composer from "./Composer";
import UserBubble from "./UserBubble";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const URL = "data:image/png;base64,AAAA";
const shot = { name: "shot.png", path: "/copies/1-shot.png" };
const notes = { name: "notes.txt", path: "/copies/2-notes.txt" };

describe("attached files", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "agent_session_attachment_preview" ? URL : true,
    );
  });

  it("previews a sent image, and only names another file", async () => {
    render(<UserBubble text="Look" attachments={[shot, notes]} />);
    expect(await screen.findByRole("img", { name: "Preview of shot.png" })).toHaveAttribute("src", URL);
    expect(screen.getByText("notes.txt")).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("saves the copy of a sent file", () => {
    render(<UserBubble text="" attachments={[notes]} />);
    fireEvent.click(screen.getByRole("button", { name: "Download notes.txt" }));
    expect(invoke).toHaveBeenCalledWith("agent_session_save_attachment", { path: notes.path, name: "notes.txt" });
  });

  it("says why a download failed", async () => {
    vi.mocked(invoke).mockRejectedValue("Automatic no longer has a copy of it.");
    render(<UserBubble text="" attachments={[notes]} />);
    fireEvent.click(screen.getByRole("button", { name: "Download notes.txt" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("no longer has a copy");
  });

  it("previews an image in the message box", async () => {
    render(<Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend attachments={[shot]} />);
    expect(await screen.findByRole("img", { name: "Preview of shot.png" })).toHaveAttribute("src", URL);
  });
});
