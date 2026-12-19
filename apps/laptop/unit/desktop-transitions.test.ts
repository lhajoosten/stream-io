import { describe, expect, it } from "vitest";
import cases from "../../../tests/fixtures/desktop-transitions.json";
import { desktopStart, readDesktop, supports1440, type DesktopAction } from "../src/setup/desktop";

const actions: DesktopAction[] = [
  "desktop_list",
  "desktop_stop",
  "desktop_status",
  "desktop_trial_0",
  "desktop_allow_0",
  "desktop_test_120",
];

function expectedProfile(name: string) {
  return name.includes("series") ? "1440p120" : "1080p";
}

describe("desktop transition replies", () => {
  it("reads the native replies in each request context", () => {
    for (const row of cases) {
      const action = actions.find((candidate) => candidate === row.command);
      if (!action || (row.role !== "host" && row.role !== "laptop")) throw new Error(row.name);
      if (row.profile !== "1080p" && row.profile !== "1440p120") throw new Error(row.name);
      expect(row.profile, row.name).toBe(expectedProfile(row.name));
      const reason = row.reply[0];
      const expected =
        reason === "listing" || reason === "running" || reason === "stopping"
          ? { kind: "active", stopping: reason === "stopping" }
          : { kind: "ended", result: { reason } };
      expect(
        readDesktop(row.reply, {
          action,
          role: row.role,
          duration: "trial",
          listing: row.listing,
          profile: row.profile,
        }),
        row.name,
      ).toEqual(expected);
    }
  });

  it("keeps manual 1080p available for a lower resolution source while series is ineligible", () => {
    const source = { index: 0, display: { number: 7, width: 1920, height: 1080 } };
    expect(supports1440("host", source)).toBe(false);
    expect(desktopStart({ role: "host", source, profile: "1080p", duration: "trial" })).toBe(
      "desktop_trial_0",
    );
    expect(desktopStart({ role: "host", source, profile: "1440p", duration: "trial" })).toBeUndefined();
    expect(supports1440("laptop")).toBe(true);
    expect(desktopStart({ role: "laptop", source: undefined, profile: "1440p", duration: "trial" })).toBe(
      "desktop_1440_trial_0",
    );
  });
});
