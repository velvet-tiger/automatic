/**
 * The message box's send rules, and its footer pickers: the Automatic list
 * they open, and the keyboard behaviour that a native select used to provide.
 */
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FooterSelect, nextOptionIndex } from "../../../components/FooterSelect";
import { setUi2 } from "../../../lib/ui2";
import Composer from "./Composer";

type Mode = "ask" | "auto" | "plan";

const OPTIONS: { value: Mode; label: string }[] = [
  { value: "ask", label: "Ask" },
  { value: "auto", label: "Auto" },
  { value: "plan", label: "Plan" },
];

/** A picker that keeps its own value, as a parent component does. */
function Picker({
  onChange,
  disabled = false,
  align,
  iconOnly = false,
}: {
  onChange: (value: Mode) => void;
  disabled?: boolean;
  align?: "start" | "end";
  iconOnly?: boolean;
}) {
  const [value, setValue] = useState<Mode>("ask");
  return (
    <FooterSelect
      label="Mode"
      icon={<span data-testid="mode-icon" />}
      value={value}
      options={OPTIONS}
      onChange={(next) => {
        setValue(next);
        onChange(next);
      }}
      disabled={disabled}
      align={align}
      iconOnly={iconOnly}
    />
  );
}

describe("FooterSelect", () => {
  it("opens an Automatic list and picks an option from it", () => {
    const onChange = vi.fn();
    render(<Picker onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "Mode" }));
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Ask", "Auto", "Plan"]);
    expect(screen.getByRole("option", { name: "Ask" })).toHaveAttribute("aria-selected", "true");

    fireEvent.click(screen.getByRole("option", { name: "Auto" }));
    expect(onChange).toHaveBeenCalledWith("auto");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Mode" })).toHaveTextContent("Auto");
  });

  it("does not call onChange when the current option is picked", () => {
    const onChange = vi.fn();
    render(<Picker onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "Mode" }));
    fireEvent.click(screen.getByRole("option", { name: "Ask" }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("focuses the current choice on open, then moves with the arrow, Home and End keys", async () => {
    const user = userEvent.setup();
    render(<Picker onChange={vi.fn()} />);

    await user.click(screen.getByRole("button", { name: "Mode" }));
    expect(screen.getByRole("option", { name: "Ask" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("option", { name: "Auto" })).toHaveFocus();
    await user.keyboard("{End}");
    expect(screen.getByRole("option", { name: "Plan" })).toHaveFocus();
    await user.keyboard("{Home}");
    expect(screen.getByRole("option", { name: "Ask" })).toHaveFocus();
  });

  it("picks the focused choice with Enter and returns focus to the picker", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Picker onChange={onChange} />);

    await user.click(screen.getByRole("button", { name: "Mode" }));
    await user.keyboard("{ArrowDown}{Enter}");
    expect(onChange).toHaveBeenCalledWith("auto");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Mode" })).toHaveFocus();
  });

  it("opens with Arrow Down from the picker", async () => {
    const user = userEvent.setup();
    render(<Picker onChange={vi.fn()} />);

    screen.getByRole("button", { name: "Mode" }).focus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("option", { name: "Ask" })).toHaveFocus();
  });

  it("closes on Escape and returns focus to the picker", async () => {
    const user = userEvent.setup();
    render(<Picker onChange={vi.fn()} />);

    await user.click(screen.getByRole("button", { name: "Mode" }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Mode" })).toHaveFocus();
  });

  it("closes when a press lands outside the picker", () => {
    render(<Picker onChange={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Mode" }));
    fireEvent.mouseDown(screen.getByRole("option", { name: "Auto" }));
    expect(screen.getByRole("listbox")).toBeTruthy();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("does not open when disabled", () => {
    render(<Picker onChange={vi.fn()} disabled />);

    const button = screen.getByRole("button", { name: "Mode" });
    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("lines the list up with the picker's right edge when align is end", () => {
    render(<Picker onChange={vi.fn()} align="end" />);

    fireEvent.click(screen.getByRole("button", { name: "Mode" }));
    expect(screen.getByRole("listbox").parentElement?.className).toContain("right-0");
  });

  it("shows only the icon, with the label as its tooltip, when iconOnly", () => {
    render(<Picker onChange={vi.fn()} iconOnly />);

    const button = screen.getByRole("button", { name: "Mode" });
    expect(button).toHaveAttribute("title", "Mode");
    expect(button.textContent).toBe("");
    expect(screen.getByTestId("mode-icon")).toBeTruthy();
  });
});

describe("nextOptionIndex", () => {
  it("moves one choice at a time and stops at either end", () => {
    expect(nextOptionIndex("ArrowDown", 0, 3)).toBe(1);
    expect(nextOptionIndex("ArrowDown", 2, 3)).toBe(2);
    expect(nextOptionIndex("ArrowUp", 2, 3)).toBe(1);
    expect(nextOptionIndex("ArrowUp", 0, 3)).toBe(0);
  });

  it("starts from the first choice when none has focus", () => {
    expect(nextOptionIndex("ArrowDown", -1, 3)).toBe(0);
  });

  it("jumps to the first and last choice", () => {
    expect(nextOptionIndex("Home", 1, 3)).toBe(0);
    expect(nextOptionIndex("End", 1, 3)).toBe(2);
  });

  it("returns null for keys that do not move focus, and for an empty list", () => {
    expect(nextOptionIndex("Enter", 0, 3)).toBeNull();
    expect(nextOptionIndex("ArrowDown", 0, 0)).toBeNull();
  });
});

describe("Composer", () => {
  const shot = { path: "/tmp/shot.png", name: "shot.png" };

  it("sends attached files with no text", () => {
    const onSubmit = vi.fn();
    render(<Composer value="  " placeholder="Message" onChange={() => {}} onSubmit={onSubmit} canSend attachments={[shot]} />);

    const send = screen.getByRole("button", { name: "Send" });
    expect(send).toBeEnabled();
    fireEvent.click(send);
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("does not send with no text and no files", () => {
    const onSubmit = vi.fn();
    render(<Composer value="  " placeholder="Message" onChange={() => {}} onSubmit={onSubmit} canSend />);

    const send = screen.getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    fireEvent.click(send);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("hides the microphone without onDictate", () => {
    render(<Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend />);

    expect(screen.queryByRole("button", { name: "Dictate a message" })).not.toBeInTheDocument();
  });

  it("shows the microphone with onDictate, unpressed until dictation starts", () => {
    const onDictate = vi.fn();
    const { rerender } = render(
      <Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onDictate={onDictate} />,
    );

    const mic = screen.getByRole("button", { name: "Dictate a message" });
    expect(mic).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(mic);
    expect(onDictate).toHaveBeenCalledTimes(1);

    rerender(
      <Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onDictate={onDictate} dictating />,
    );
    const stop = screen.getByRole("button", { name: "Stop dictation" });
    expect(stop).toHaveAttribute("aria-pressed", "true");
    expect(stop).toHaveAttribute("title", "Stop dictation");
  });

  it("stops dictation on Escape, and only while dictating", () => {
    const onDictate = vi.fn();
    const { rerender } = render(
      <Composer value="hi" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onDictate={onDictate} />,
    );
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Message" }), { key: "Escape" });
    expect(onDictate).not.toHaveBeenCalled();

    rerender(
      <Composer value="hi" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onDictate={onDictate} dictating />,
    );
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Message" }), { key: "Escape" });
    expect(onDictate).toHaveBeenCalledTimes(1);
  });

  it("stops dictation before it sends", () => {
    const calls: string[] = [];
    render(
      <Composer
        value="hello"
        placeholder="Message"
        onChange={() => {}}
        onSubmit={() => calls.push("submit")}
        canSend
        onDictate={() => calls.push("dictate")}
        dictating
      />,
    );
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Message" }), { key: "Enter" });
    expect(calls).toEqual(["dictate", "submit"]);
  });

  it("shows a dictation problem and lets the user close it", () => {
    const onDismiss = vi.fn();
    render(
      <Composer
        value=""
        placeholder="Message"
        onChange={() => {}}
        onSubmit={() => {}}
        canSend
        onDictate={() => {}}
        dictationNotice="Automatic is not allowed to use the microphone."
        onDismissDictationNotice={onDismiss}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Automatic is not allowed to use the microphone.");
    expect(screen.getByRole("textbox", { name: "Message" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Close dictation message" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });
});

describe("Composer in UI 2.0", () => {
  beforeEach(() => setUi2(true));
  afterEach(() => act(() => setUi2(false)));

  /** The row under the text that holds the pickers. */
  const footer = () => screen.getByText("pickers").closest("div")!;

  it("sends from the footer", () => {
    const onSubmit = vi.fn();
    render(<Composer value="hello" placeholder="Message" onChange={() => {}} onSubmit={onSubmit} canSend left={<span>pickers</span>} />);
    const send = screen.getByRole("button", { name: "Send" });
    expect(footer().parentElement).toContainElement(send);
    expect(screen.getByRole("textbox").parentElement).not.toContainElement(send);
    fireEvent.click(send);
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("stops a running turn from the footer", () => {
    const onStop = vi.fn();
    render(
      <Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onStop={onStop} left={<span>pickers</span>} />,
    );
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    const stop = screen.getByRole("button", { name: "Stop this turn" });
    expect(screen.getByRole("textbox").parentElement).not.toContainElement(stop);
    fireEvent.click(stop);
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it("pauses from the footer, beside Stop", () => {
    const onPause = vi.fn();
    render(
      <Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onStop={() => {}} onPause={onPause} left={<span>pickers</span>} />,
    );
    const pause = screen.getByRole("button", { name: "Pause this session" });
    expect(pause.parentElement).toContainElement(screen.getByRole("button", { name: "Stop this turn" }));
    expect(screen.getByRole("textbox").parentElement).not.toContainElement(pause);
    fireEvent.click(pause);
    expect(onPause).toHaveBeenCalledTimes(1);
  });
});

describe("Composer in a narrow box", () => {
  it("names the Skills button without relying on its text", () => {
    render(<Composer value="" placeholder="Message" onChange={() => {}} onSubmit={() => {}} canSend onSkills={() => {}} />);
    expect(screen.getByRole("button", { name: "Skills" })).toHaveAttribute("aria-label", "Skills");
  });

  it("gives a picker whose value can hide a tooltip with that value", () => {
    render(<FooterSelect label="Mode" value="auto" options={OPTIONS} onChange={() => {}} valueClassName="sr-only" />);
    expect(screen.getByRole("button", { name: "Mode" })).toHaveAttribute("title", "Mode: Auto");
  });
});
