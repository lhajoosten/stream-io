import { describe, expect, it } from "vitest";
import cases from "../../../tests/fixtures/desktop-commands.json";
import { desktopStart, readDesktop, type DesktopAction } from "../src/setup/desktop";

function command(name: string) {
  const row = cases.find((entry) => entry.name === name);
  if (!row) throw new Error(`Missing case: ${name}`);
  return row.command;
}

// Only replies to valid requests reach the UI; native-only rejection cases
// still share the same command strings with the Rust tests.
describe("desktop command and reply cases", () => {
  it("generates collected manual requests without changing selection ordinals", () => {
    expect(
      desktopStart({
        role: "laptop",
        source: undefined,
        profile: "1440p",
        duration: "trial",
        bitrate: "120",
        collect: true,
      }),
    ).toBe(command("management blocks manual start"));
    expect(
      desktopStart({
        role: "host",
        source: { index: 1, display: { number: 3, width: 2560, height: 1440 } },
        profile: "1440p",
        duration: "session",
        bitrate: "240",
        collect: true,
      }),
    ).toBe(command("host selection requires fresh inventory"));
  });

  it("reads native state replies in the context of their requests", () => {
    const actions: DesktopAction[] = [
      "desktop_status",
      "desktop_stop",
      "desktop_collect_b120_1440_trial_0",
      "desktop_test_120",
    ];
    for (const row of cases.filter((entry) => entry.reply !== null)) {
      const action = actions.find((value) => value === row.command);
      if (!action) throw new Error(`Unexpected command: ${row.name}`);
      if (row.role !== "host" && row.role !== "laptop") throw new Error(`Unexpected role: ${row.role}`);
      if (!["ready", "managing", "cleanup"].includes(row.state)) {
        throw new Error(`Unexpected state: ${row.state}`);
      }
      const reason = row.reply?.[0];
      expect(
        readDesktop(row.reply, {
          action,
          role: row.role,
          duration: "trial",
          listing: false,
          profile: action === "desktop_test_120" ? "1440p120" : "1440p",
        }),
      ).toEqual({ kind: "ended", result: { reason } });
    }
  });
});
