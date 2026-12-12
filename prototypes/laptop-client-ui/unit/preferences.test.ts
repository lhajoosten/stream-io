import { describe, expect, it } from "vitest";
import { canSaveWorking, choices, supported } from "../src/preferences/usePreferences";

describe("saving a simulated working preset", () => {
  it.each(choices)("only saves %s while it is still the next request", (current) => {
    for (const next of choices) {
      expect(canSaveWorking(current, next, false)).toBe(current === next);
      expect(canSaveWorking(current, next, true)).toBe(current === next && supported(current, true));
    }
  });

  it("rejects a declined request before and after a reset", () => {
    expect(canSaveWorking("High Quality", "High Quality", true)).toBe(false);
    expect(canSaveWorking("High Quality", "Balanced", true)).toBe(false);
    expect(canSaveWorking("Balanced", "Balanced", true)).toBe(true);
  });
});
