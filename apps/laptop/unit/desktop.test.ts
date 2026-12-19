import { describe, expect, it } from "vitest";
import { desktopStart, effectiveMbps, readDesktop } from "../src/setup/desktop";

const hostList = (reply: unknown) =>
  readDesktop(reply, {
    action: "desktop_status",
    role: "host",
    duration: "trial",
    listing: true,
    profile: "1080p",
  });
const host = (reply: unknown) =>
  readDesktop(reply, {
    action: "desktop_status",
    role: "host",
    duration: "trial",
    listing: false,
    profile: "1080p",
  });
const laptop = (reply: unknown) =>
  readDesktop(reply, {
    action: "desktop_status",
    role: "laptop",
    duration: "session",
    listing: false,
    profile: "1440p",
  });

const unavailable = [[1, null, null, null], null, null, null, null, null, null, null, null, null, null, null];
const oneSkip = unavailable.with(0, [1, null, null, 2]);
const noTiming = unavailable.with(0, [1, 1, null, null]);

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
      [[1, 2880, 1600]],
      [[1, 2880, 1800]],
      Array.from({ length: 17 }, (_, i) => [i + 1, 1920, 1080]),
    ])
      expect(() => hostList(["listed", data])).toThrow();
    for (const reply of [
      ["listed", [], "private"],
      ["running", null],
      ["complete", [15, 900, 0, null, 0, 900, 0, unavailable]],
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
    expect(() =>
      readDesktop(["running", null], {
        action: "desktop_stop",
        role: "host",
        duration: "trial",
        listing: false,
        profile: "1080p",
      }),
    ).toThrow();
  });

  it("requires the selected budget, local-only paints, integer measurements and consistent tick accounting", () => {
    expect(host(["complete", [15, 899, 1, null, 17900, 78654, 1, oneSkip]])).toEqual({
      kind: "ended",
      result: {
        reason: "complete",
        pictures: 899,
        skipped: 1,
        paints: null,
        elapsedMs: 17900,
        payloadBytes: 78654,
        longestSkip: 1,
        timings: {
          acquisitions: 1,
          acquisitionPaints: null,
          handoff: null,
          activeUs: null,
          sourceToEncoded: null,
          encodedToSend: null,
          exchange: null,
          receiveToDecode: null,
          decodeToPaint: null,
          paintGap: null,
          ackWait: null,
          skipEndTick: 2,
          tlsWrite: null,
          tcpRttUs: null,
          retransmittedBytes: null,
        },
      },
    });
    expect(laptop(["complete", [3900, 234000, 0, 234000, 3900000, 8000000000, 0, noTiming]])).toMatchObject({
      result: { paints: 234000 },
    });
    expect(laptop(["complete", [3900, 2, 233998, 1, 1, 20, 0, noTiming]])).toMatchObject({
      result: { paints: 1 },
    });
    for (const data of [
      [15, 900, 0, 0, 1, 234000, 0],
      [3900, 0, 234000, 0, 0, 234000, 0],
      [3900, 1, 233999, 0, 1, 234000, 0],
      [3900, 1, 233999, null, 1, 234000, 0],
      [3900, 1, 233999, 2, 1, 234000, 0],
      [3900, 1, 233999, 1.5, 1, 234000, 0],
      [3900, 1, 233999, 1, -1, 234000, 0],
      [3900, 1, 233999, 1, Number.MAX_SAFE_INTEGER + 1, 234000, 0],
      [3900, 1, 233999, 1, 1, "extra", 234000, 0],
      [3900, 2, 233999, 1, 1, 234000, 0],
      [3900, 234001, -1, 1, 1, 234000, 0],
      [3900, 1.5, 233998.5, 1, 1, 234000, 0],
      [3900, 2, 233998, 1, 1, 1, 0],
      [3900, 2, 233998, 1, 1, 2097153, 0],
      [3900, 2, 233998, 1, 1, 50.5, 0],
      [3900, 2, 233998, 1, 1, 20, 233999],
      [3900, 1, 233999, 1, 1, 20, 1],
      [3900, 2, 233998, 1, 1, 20, -1],
      [3900, 2, 233998, 1, 1, 20, 0.5],
    ])
      expect(() => laptop(["complete", [...data, noTiming]])).toThrow();
    expect(() => host(["complete", [15, 900, 0, 900, 1, 900, 0, unavailable]])).toThrow();
  });

  it("validates sample coverage, role, clock intervals and source ticks for each stage", () => {
    const sample = [2, 0, 4, 7, 233999];
    const valid = [
      [2, 1, sample, null],
      12000,
      sample,
      sample,
      sample,
      sample,
      sample,
      [1, 7, 7, 7, 233999],
      null,
      null,
      800,
      0,
    ];
    const complete = (timings: unknown) => laptop(["complete", [3900, 3, 233997, 2, 20, 1000, 0, timings]]);
    expect(complete(valid)).toMatchObject({
      result: {
        timings: {
          acquisitions: 2,
          activeUs: 12000,
          receiveToDecode: {
            samples: 2,
            p95Us: 0,
            p99Us: 4,
            maxUs: 7,
            worstTick: 233999,
          },
        },
      },
    });
    for (const invalid of [
      null,
      valid.slice(1),
      [...valid, null],
      valid.with(0, [0, 0, null, null]),
      valid.with(0, [4, 1, null, null]),
      valid.with(0, [2, 0, null, null]),
      valid.with(0, [2, 3, null, null]),
      valid.with(0, [2, null, null, null]),
      valid.with(0, [2, 1, sample.with(0, 4), null]),
      valid.with(0, [2, 1, null, 7]),
      valid.with(1, 0),
      valid.with(1, Number.MAX_SAFE_INTEGER + 1),
      valid.with(2, sample.with(0, 3)),
      valid.with(3, sample.with(0, 4)),
      valid.with(4, sample.with(0, 0)),
      valid.with(5, sample.with(1, -1)),
      valid.with(4, sample.with(2, 8)),
      valid.with(5, sample.with(1, 5)),
      valid.with(2, sample.with(4, 234000)),
      valid.with(3, [...sample, 0]),
      valid.with(4, sample.with(3, 1.5)),
      valid.with(5, "private"),
      valid.with(6, sample.with(0, 3)),
      valid.with(7, sample),
      valid.with(8, sample),
      valid.with(9, sample),
      valid.with(10, -1),
      valid.with(11, 0x100000000),
    ])
      expect(() => complete(invalid)).toThrow();
    for (const tick of [null, 1, 1.5, 900]) {
      const badSkip = unavailable.with(0, [1, null, null, tick]);
      expect(() => host(["complete", [15, 899, 1, null, 17900, 78654, 1, badSkip]])).toThrow();
    }
    for (const index of [5, 6, 7, 8, 9]) {
      expect(() =>
        host(["complete", [15, 899, 1, null, 17900, 78654, 1, oneSkip.with(index, [1, 0, 0, 0, 1])]]),
      ).toThrow();
    }
  });

  it("allows only matching host encoder observations and keeps generic results", () => {
    const exit = ["failed", ["encode", false, "exit_error"]];
    expect(host(exit)).toMatchObject({
      result: {
        reason: "failed",
        stage: "encode",
        encoderDetail: "Before streaming · Encoder exited with an error (1).",
      },
    });
    expect(host(["timeout", ["encode", true, "inactivity"]])).toMatchObject({
      result: {
        reason: "timeout",
        stage: "encode",
        encoderDetail: expect.stringContaining("During streaming"),
      },
    });
    expect(host(["failed", "encode"])).toEqual({
      kind: "ended",
      result: { reason: "failed", stage: "encode" },
    });
    expect(() => laptop(exit)).toThrow();
    expect(() => hostList(exit)).toThrow();
    for (const reply of [
      ["failed", ["encode", false, "inactivity"]],
      ["timeout", ["encode", true, "exit_other"]],
      ["failed", ["decode", true, "exit_error"]],
      ["failed", ["encode", 1, "exit_error"]],
      ["failed", ["encode", false, "exit_error", "private"]],
      ["failed", ["encode", false, "__proto__"]],
      ["failed", ["encode", false, "category=error stage=private"]],
    ])
      expect(() => host(reply)).toThrow();
  });

  it("accepts a discovery port conflict only for a gaming PC sharing attempt", () => {
    const reply = ["failed", "host_discovery_port_in_use"];
    expect(host(reply)).toEqual({
      kind: "ended",
      result: { reason: "failed", stage: "host_discovery_port_in_use" },
    });
    expect(() => hostList(reply)).toThrow();
    expect(() => laptop(reply)).toThrow();
    expect(() => host(["timeout", "host_discovery_port_in_use"])).toThrow();
    expect(() => host(["failed", "host_port_in_use"])).toThrow();
  });
});

describe("explicit desktop starts", () => {
  const full = { index: 0, display: { number: 3, width: 1920, height: 1080 } };
  const high = { index: 15, display: { number: 1, width: 2560, height: 1440 } };
  for (const duration of ["1m", "5m", "15m", "60m"] as const) {
    for (const [profile, prefix, mbps] of [
      ["1080p", "", 8],
      ["1440p", "1440_", 8],
      ["1440p120", "1440_120_", 60],
      ["1600p120", "1600_120_", 60],
      ["1800p120", "1800_120_", 60],
    ] as const) {
      it(`${profile} ${duration} uses the selected bitrate and retains the original action by default`, () => {
        for (const bitrate of ["default", "120", "240"] as const) {
          const override = bitrate === "default" ? "" : `b${bitrate}_`;
          expect(effectiveMbps(profile, bitrate)).toBe(bitrate === "default" ? mbps : Number(bitrate));
          const stem = `desktop_${override}${prefix}${duration}_`;
          expect(
            desktopStart({
              role: "host",
              source: high,
              profile,
              duration,
              bitrate,
            }),
          ).toBe(`${stem}15`);
          expect(
            desktopStart({
              role: "laptop",
              source: undefined,
              profile,
              duration,
              bitrate,
            }),
          ).toBe(`${stem}0`);
          expect(
            desktopStart({
              role: "host",
              source: full,
              profile,
              duration,
              bitrate,
            }),
          ).toBe(profile === "1080p" ? `${stem}0` : undefined);
        }
      });
    }
    for (const height of [1440, 1600, 1800] as const) {
      it(`${duration} at ${height}p120 requires the full source and preserves ordinals on both devices`, () => {
        const profile = `${height}p120` as const;
        expect(desktopStart({ role: "host", source: high, profile, duration: duration })).toBe(
          `desktop_${height}_120_${duration}_15`,
        );
        expect(desktopStart({ role: "laptop", source: undefined, profile, duration: duration })).toBe(
          `desktop_${height}_120_${duration}_0`,
        );
        for (const source of [undefined, full, { ...high, index: 16 }])
          expect(desktopStart({ role: "host", source, profile, duration: duration })).toBeUndefined();
      });
      it(`${duration} at ${height}p120 checks 120 fps accounting and refuses 60 fps results`, () => {
        const seconds = { "1m": 60, "5m": 300, "15m": 900, "60m": 3600 }[duration];
        const budget = seconds * 120;
        for (const role of ["host", "laptop"] as const) {
          const paints = role === "host" ? null : 1;
          const complete = (pictures: number, skipped: number, observedPaints = paints) =>
            readDesktop(
              [
                "complete",
                [
                  seconds,
                  pictures,
                  skipped,
                  observedPaints,
                  100,
                  pictures,
                  0,
                  role === "host" ? unavailable : noTiming,
                ],
              ],
              {
                action: "desktop_status",
                role,
                duration,
                listing: false,
                profile: `${height}p120`,
              },
            );
          expect(complete(budget, 0)).toMatchObject({ result: { pictures: budget, paints } });
          expect(complete(1, budget - 1)).toMatchObject({ result: { pictures: 1, paints } });
          expect(() => complete(budget, 0, 0)).toThrow();
          expect(() => complete(budget / 2, 0)).toThrow();
          expect(() => complete(budget + 1, -1)).toThrow();
          expect(() => complete(0, budget)).toThrow();
          expect(() =>
            readDesktop(
              [
                "complete",
                [seconds, budget, 0, paints, 100, budget, 0, role === "host" ? unavailable : noTiming],
              ],
              { action: "desktop_status", role, duration, listing: false, profile: "1440p" },
            ),
          ).toThrow();
        }
      });
    }
    it(`${duration} uses distinct resolution commands and the native ordinal`, () => {
      expect(desktopStart({ role: "host", source: full, profile: "1080p", duration: duration })).toBe(
        `desktop_${duration}_0`,
      );
      expect(desktopStart({ role: "host", source: high, profile: "1080p", duration: duration })).toBe(
        `desktop_${duration}_15`,
      );
      expect(desktopStart({ role: "host", source: high, profile: "1440p", duration: duration })).toBe(
        `desktop_1440_${duration}_15`,
      );
      expect(desktopStart({ role: "laptop", source: undefined, profile: "1440p", duration: duration })).toBe(
        `desktop_1440_${duration}_0`,
      );
      expect(desktopStart({ role: "laptop", source: undefined, profile: "1080p", duration: duration })).toBe(
        `desktop_${duration}_0`,
      );
    });
    it(`${duration} refuses missing and incompatible selections without fallback`, () => {
      expect(
        desktopStart({ role: "host", source: undefined, profile: "1080p", duration: duration }),
      ).toBeUndefined();
      expect(
        desktopStart({ role: "host", source: undefined, profile: "1440p", duration: duration }),
      ).toBeUndefined();
      expect(
        desktopStart({ role: "host", source: full, profile: "1440p", duration: duration }),
      ).toBeUndefined();
      expect(
        desktopStart({ role: "host", source: { ...high, index: 16 }, profile: "1440p", duration: duration }),
      ).toBeUndefined();
    });
  }
});

describe("bounded desktop history", () => {
  const laptopSummary = [1, 52000, 1, 0, 0, 0, 0];
  const rows = [
    [9, 3, 0, 0],
    [10, 4, 52000, 0],
    [8, 4, 0, 1],
  ];
  const history = [3, laptopSummary, rows, null, null, [rows[1]]];
  it("preserves interrupted outcomes and local event order", () => {
    expect(laptop(["timeout", "decode", history])).toMatchObject({
      kind: "ended",
      result: { reason: "timeout", stage: "decode" },
      history: { total: 3, events: [{ tick: 3 }, { tick: 4 }, { tick: 4 }] },
    });
    expect(laptop(["cleanup", null, history])).toMatchObject({ result: { reason: "cleanup" } });
  });
  it("discards malformed diagnostics without masking the original failure", () => {
    for (const bad of [
      null,
      "private",
      history.with(0, 2),
      history.with(1, [...laptopSummary, "raw"]),
      history.with(2, rows.with(0, [1, 1, 0, 0])),
      history.with(2, rows.with(1, [10, 234000, 1, 0])),
      history.with(2, rows.with(2, [8, 0, 0, 4])),
      history.with(2, rows.with(0, [9, 0, 0, 0, "private"])),
      [257, laptopSummary, Array(257).fill(rows[0]), null, null, []],
    ]) {
      expect(laptop(["failed", "decode", bad])).toEqual({
        kind: "ended",
        result: { reason: "failed", stage: "decode" },
      });
    }
  });
});

it("retains a full 120 fps history with earlier maxima and two outstanding sends", () => {
  const events = Array.from({ length: 256 }, (_, i) => [11, i + 4, 21, 2]);
  const history = [
    400,
    [0, 0, 0, 0, 0, 2, 2],
    events,
    null,
    null,
    [
      [3, 1, 2340, 1],
      [11, 2, 550, 2],
      [16, 1, 5010, 2],
      [17, 1, 3340, 2],
    ],
  ];
  const reply = ["failed", "transfer", history];
  const session = readDesktop(reply, {
    action: "desktop_status",
    role: "host",
    duration: "trial",
    listing: false,
    profile: "1440p120",
  });
  expect(session).toMatchObject({ history: { total: 400, peak: 2, skipped: 2 } });
  if (session.kind !== "ended") throw new Error();
  expect(session.history?.events).toHaveLength(256);
  expect(session.history?.maxima[2]).toMatchObject({
    tick: 1,
    durationUs: 5010,
    label: "Full-window ACK wait",
  });
  expect(host(reply)).toEqual({ kind: "ended", result: { reason: "failed", stage: "transfer" } });
});

it.each([
  ["1m", 60],
  ["5m", 300],
  ["15m", 900],
  ["60m", 3600],
] as const)("bounds %s reports and history for both endpoints and frame rates", (duration, seconds) => {
  for (const profile of ["1080p", "1440p120"] as const) {
    for (const role of ["host", "laptop"] as const) {
      checkDurationBoundary(duration, seconds, profile, role);
    }
  }
});

function checkDurationBoundary(
  duration: import("../src/setup/desktop").Duration,
  seconds: number,
  profile: "1080p" | "1440p120",
  role: "host" | "laptop",
) {
  const budget = seconds * (profile === "1080p" ? 60 : 120);
  const request = { action: "desktop_status", role, duration, listing: false, profile } as const;
  const timings = role === "host" ? unavailable : noTiming;
  const paints = role === "host" ? null : 1;
  const history = (tick: number) => [
    1,
    [0, 0, 0, 0, 0, 0, 0],
    [[role === "host" ? 3 : 9, tick, 0, 0]],
    null,
    null,
    [],
  ];
  const reply = (length: number, skipped: number, tick: number) => [
    "complete",
    [length, 1, skipped, paints, 1, 1, 0, timings],
    history(tick),
  ];
  expect(readDesktop(reply(seconds, budget - 1, budget - 1), request)).toHaveProperty("history");
  expect(readDesktop(reply(seconds, budget - 1, budget), request)).not.toHaveProperty("history");
  expect(() => readDesktop(reply(seconds + 1, budget - 1, 0), request)).toThrow();
  expect(() => readDesktop(reply(seconds, budget, 0), request)).toThrow();
}
