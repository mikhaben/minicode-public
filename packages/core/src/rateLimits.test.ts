import { describe, expect, it } from "vitest";
import { formatResetDuration, formatUsageLimitReset, usageLimitNotice } from "./rateLimits";

describe("formatResetDuration", () => {
  it("floors to whole units", () => {
    expect(formatResetDuration(47 * 60_000)).toBe("47m");
    expect(formatResetDuration(3 * 3_600_000 + 54 * 60_000)).toBe("3h 54m");
    expect(formatResetDuration(3 * 3_600_000)).toBe("3h");
    expect(formatResetDuration(6 * 86_400_000 + 7 * 3_600_000)).toBe("6d 7h");
    expect(formatResetDuration(2 * 86_400_000)).toBe("2d");
  });

  it("reports an expired window as now", () => {
    expect(formatResetDuration(0)).toBe("now");
    expect(formatResetDuration(-1_000)).toBe("now");
  });
});

describe("formatUsageLimitReset", () => {
  // Defects: the date shown for a reset later today, missing for one on another day, or the user's clock ignored.
  it("shows the reset time, its date when not today, and what is left", () => {
    const now = new Date(2026, 8, 25, 22, 34).getTime();
    const today = new Date(2026, 8, 25, 23, 50).getTime();
    expect(formatUsageLimitReset(today, now, "24h", "en-GB")).toBe("23:50 · in 1h 16m");
    const tomorrow = new Date(2026, 8, 26, 3, 16).getTime();
    expect(formatUsageLimitReset(tomorrow, now, "24h", "en-US")).toBe("Sep 26, 03:16 · in 4h 42m");
    expect(formatUsageLimitReset(tomorrow, now, "12h", "en-US")).toMatch(/^Sep 26, 3:16\sAM · in 4h 42m$/);
  });
});

describe("usageLimitNotice", () => {
  it("distinguishes an observed future reset, an elapsed deadline and no known reset", () => {
    const now = new Date(2026, 8, 25, 22, 34).getTime();
    const later = new Date(2026, 8, 25, 23, 50).getTime();
    expect(usageLimitNotice({ resetsAt: later }, now, "24h")).toEqual({
      waiting: true, text: expect.stringMatching(/^The turn stopped here\. The window resets .+ · in 1h 16m\.$/), blocked: false,
    });
    expect(usageLimitNotice({ resetsAt: now - 1 }, now, "24h")).toEqual({
      waiting: false, text: "The turn stopped here. The window has reset.", blocked: false,
    });
    expect(usageLimitNotice({ resetsAt: null }, now, "24h")).toEqual({
      waiting: false, text: "The turn stopped here. Reset time unknown.", blocked: false,
    });
  });

  it("does not advertise a reset or provider action for an account refusal", () => {
    const now = new Date(2026, 8, 25, 22, 34).getTime();
    expect(usageLimitNotice({ resetsAt: now + 60 * 60_000, accountBlock: "creditsExhausted" }, now, "24h")).toEqual({
      waiting: false, text: "The account refused this turn. It won't continue by itself.", blocked: true,
    });
  });
});
