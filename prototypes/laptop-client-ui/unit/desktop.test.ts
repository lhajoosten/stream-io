import { describe, expect, it } from "vitest";
import { desktopStart, readDesktop } from "../src/setup/desktop";

const hostList = (reply: unknown) => readDesktop(reply, "desktop_status", "host", "trial", true);
const host = (reply: unknown) => readDesktop(reply, "desktop_status", "host", "trial", false);
const laptop = (reply: unknown) => readDesktop(reply, "desktop_status", "laptop", "session", false);

describe("paired desktop bridge", () => {
  it("preserves native order, allowing duplicate dimensions and nonconsecutive display numbers", () => {
    expect(
      hostList([
        "listed",
        [
          [99999, 2560, 1440],
          [1, 2560, 1440],
          [4, 1920, 1080],
        ],
      ]),
    ).toEqual({
      kind: "listed",
      displays: [
        { number: 99999, width: 2560, height: 1440 },
        { number: 1, width: 2560, height: 1440 },
        { number: 4, width: 1920, height: 1080 },
      ],
    });
    expect(hostList(["listed", []])).toEqual({ kind: "listed", displays: [] });
    expect(hostList(["failed", "approval"])).toEqual({
      kind: "ended",
      result: { reason: "failed", stage: "approval" },
    });
  });

  it("rejects ambiguous display metadata, out-of-bounds replies, extra fields and mismatched operations", () => {
    const display = [1, 1920, 1080];
    for (const data of [
      null,
      [null],
      ["DISPLAY1"],
      [display, display],
      [[1, 1920, 1080, 0]],
      [[0, 1920, 1080]],
      [[100000, 1920, 1080]],
      [[1.1, 1920, 1080]],
      [["1", 1920, 1080]],
      [[1, 1920, 1440]],
      [[1, 3840, 2160]],
      Array.from({ length: 17 }, (_, i) => [i + 1, 1920, 1080]),
    ])
      expect(() => hostList(["listed", data])).toThrow();
    for (const reply of [
      ["listed", [], "private"],
      ["running", null],
      ["complete", [15, 900, 0, null, 0]],
    ])
      expect(() => hostList(reply)).toThrow();
    for (const reply of [
      ["listed", []],
      ["listing", null],
      ["viewer", null],
      ["failed", "decode"],
      ["failed", "save"],
      ["failed", "toString"],
      ["failed", "__proto__"],
      ["failed", "unknown"],
      ["cancelled", "private"],
      [null, null],
      ["busy", null, "private"],
    ])
      expect(() => host(reply)).toThrow();
    expect(() => laptop(["timeout", "encode"])).toThrow();
    expect(() => readDesktop(["running", null], "desktop_stop", "host", "trial", false)).toThrow();
  });

  it("requires the selected budget, local-only paints, integer measurements and consistent tick accounting", () => {
    expect(host(["complete", [15, 899, 1, null, 17900]])).toEqual({
      kind: "ended",
      result: { reason: "complete", pictures: 899, skipped: 1, paints: null, elapsedMs: 17900 },
    });
    expect(laptop(["complete", [3900, 234000, 0, 234000, 3900000]])).toMatchObject({
      result: { paints: 234000 },
    });
    expect(laptop(["complete", [3900, 1, 233999, 0, 1]])).toMatchObject({ result: { paints: 0 } });
    for (const data of [
      [15, 900, 0, 0, 1],
      [3900, 0, 234000, 0, 0],
      [3900, 1, 233999, null, 1],
      [3900, 1, 233999, 2, 1],
      [3900, 1, 233999, 1.5, 1],
      [3900, 1, 233999, 1, -1],
      [3900, 1, 233999, 1, Number.MAX_SAFE_INTEGER + 1],
      [3900, 1, 233999, 1, 1, "extra"],
      [3900, 2, 233999, 1, 1],
      [3900, 234001, -1, 1, 1],
      [3900, 1.5, 233998.5, 1, 1],
    ])
      expect(() => laptop(["complete", data])).toThrow();
    expect(() => host(["complete", [15, 900, 0, 900, 1]])).toThrow();
  });
});

describe("explicit desktop starts", () => {
  const full = { index: 0, display: { number: 3, width: 1920, height: 1080 } };
  const high = { index: 15, display: { number: 1, width: 2560, height: 1440 } };
  for (const duration of ["trial", "session"] as const) {
    it(`${duration} uses distinct resolution commands and the native ordinal`, () => {
      expect(desktopStart("host", full, "1080p", duration)).toBe(`desktop_${duration}_0`);
      expect(desktopStart("host", high, "1080p", duration)).toBe(`desktop_${duration}_15`);
      expect(desktopStart("host", high, "1440p", duration)).toBe(`desktop_1440_${duration}_15`);
      expect(desktopStart("laptop", undefined, "1440p", duration)).toBe(`desktop_1440_${duration}_0`);
      expect(desktopStart("laptop", undefined, "1080p", duration)).toBe(`desktop_${duration}_0`);
    });
    it(`${duration} refuses missing and incompatible selections without fallback`, () => {
      expect(desktopStart("host", undefined, "1080p", duration)).toBeUndefined();
      expect(desktopStart("host", undefined, "1440p", duration)).toBeUndefined();
      expect(desktopStart("host", full, "1440p", duration)).toBeUndefined();
      expect(desktopStart("host", { ...high, index: 16 }, "1440p", duration)).toBeUndefined();
    });
  }
});
