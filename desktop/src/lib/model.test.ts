import { describe, expect, it } from "vitest";
import { formatDuration, isDialable, nameFromMachine, normalizeNumber, otpIn, prettyNumber, endedCallDirection, gifLink, isSameMessage, shouldShowCallPanel, silentCallLimitMs, confirmLimitMs } from "./model";

describe("numbers", () => {
  it("normalizes formatting but keeps a leading plus", () => {
    expect(normalizeNumber("+91 98450-12345")).toBe("+919845012345");
    expect(normalizeNumber("(555) 010-9999")).toBe("5550109999");
    expect(normalizeNumber("AMAZON")).toBe("AMAZON");
  });
  it("accepts only dialable numbers", () => {
    expect(isDialable("+919845012345")).toBe(true);
    expect(isDialable("12")).toBe(false);
    expect(isDialable("1234567890123456")).toBe(false);
    expect(isDialable("JD-BANK")).toBe(false);
  });
  it("groups international numbers for display", () => {
    expect(prettyNumber("+919845012345")).toBe("+91 98450 12345");
    expect(prettyNumber("+15550109999")).toBe("+1 (555) 010-9999");
    expect(prettyNumber("12345")).toBe("12345");
  });
});

describe("helpers", () => {
  it("finds one-time codes", () => {
    expect(otpIn("Your verification code is 482913. Do not share.")).toBe("482913");
    expect(otpIn("Lunch at 1pm?")).toBeNull();
  });
  it("formats durations", () => {
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3725)).toBe("1:02:05");
  });
});

describe("nameFromMachine", () => {
  it("finds a first name in common computer names", () => {
    expect(nameFromMachine("Saraths-MacBook-Pro")).toBe("Sarath");
    expect(nameFromMachine("Sarath’s MacBook Pro")).toBe("Sarath");
    expect(nameFromMachine("priya-laptop")).toBe("Priya");
    expect(nameFromMachine("Anita-PC.local")).toBe("Anita");
  });
  it("returns nothing when the name holds no first name", () => {
    expect(nameFromMachine("DESKTOP-4F2K9")).toBe("");
    expect(nameFromMachine("ubuntu")).toBe("");
    expect(nameFromMachine("")).toBe("");
    expect(nameFromMachine("localhost")).toBe("");
  });
});

describe("parity with the Mac app", () => {
  it("shows the floating call window only when the main one is out of sight, or ringing behind another app", () => {
    expect(shouldShowCallPanel("RINGING_INCOMING", true, true)).toBe(false);
    expect(shouldShowCallPanel("RINGING_INCOMING", true, false)).toBe(true);
    expect(shouldShowCallPanel("RINGING_INCOMING", false, false)).toBe(true);
    expect(shouldShowCallPanel("ACTIVE", true, false)).toBe(false);
    expect(shouldShowCallPanel("ACTIVE", false, false)).toBe(true);
    expect(shouldShowCallPanel("DISCONNECTED", false, false)).toBe(false);
  });
  it("recognises a text that arrives twice", () => {
    const m = { body: "hello ", ts: 10_000, dir: "INCOMING" as const };
    expect(isSameMessage(m, { ...m, body: "hello", ts: 13_000 })).toBe(true);
    expect(isSameMessage(m, { ...m, ts: 16_000 })).toBe(false);
    expect(isSameMessage(m, { ...m, dir: "OUTGOING" })).toBe(false);
  });
  it("lists a declined call as declined", () => {
    expect(endedCallDirection({ outgoing: false, wasActive: false, rejected: true })).toBe("rejected");
    expect(endedCallDirection({ outgoing: false, wasActive: false, rejected: false })).toBe("missed");
    expect(endedCallDirection({ outgoing: false, wasActive: true, rejected: true })).toBe("incoming");
    expect(endedCallDirection({ outgoing: true, wasActive: false, rejected: false })).toBe("outgoing");
  });
  it("accepts GIF links only", () => {
    expect(gifLink("https://giphy.com/gifs/x")).toBeTruthy();
    expect(gifLink("https://example.com/a.gif")).toBeTruthy();
    expect(gifLink("https://notgiphy.com/x")).toBeNull();
    expect(gifLink("javascript:alert(1)")).toBeNull();
  });
});

describe("calls the phone stopped talking about", () => {
  it("gives up on a silent ringing or dialing call, never on a connected one", () => {
    expect(silentCallLimitMs("RINGING_INCOMING")).toBe(90_000);
    expect(silentCallLimitMs("DIALING_OUTGOING")).toBe(90_000);
    expect(silentCallLimitMs("ACTIVE")).toBeNull();
    expect(silentCallLimitMs("HOLDING")).toBeNull();
  });
  it("waits only for commands that must change the call", () => {
    expect(confirmLimitMs("REJECT")).toBe(6_000);
    expect(confirmLimitMs("END_CALL")).toBe(6_000);
    expect(confirmLimitMs("ANSWER")).toBe(12_000);
    expect(confirmLimitMs("TOGGLE_MUTE")).toBeNull();
  });
});
