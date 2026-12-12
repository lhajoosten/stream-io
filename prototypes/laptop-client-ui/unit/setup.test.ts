import { describe, expect, it } from "vitest";
import { measurements, outcome, readSession } from "../src/setup/session";

function report(reason: string, counters: unknown, connected = true, received = true) {
  const session = readSession([reason, [false, connected, received, counters]]);
  if (session.kind !== "ended") throw new Error();
  return session.report;
}

describe("setup evidence", () => {
  it("separates timing failure from completed playback", () => {
    const complete = report("complete", [600, 600, 0, 0, 100000000, true]);
    const failed = report("complete", [600, 600, 0, 2, 120000000, false]);
    expect(outcome(complete)[0]).toBe("Playback complete");
    expect(outcome(failed)[0]).toBe("Timing failed");
    expect(measurements(complete)).toContainEqual(["Distinct paint rate", "60.0000 paints/s"]);
    expect(measurements(failed)).toContainEqual(["Distinct paint rate", "50.0000 paints/s"]);
    expect(measurements(failed)).toContainEqual(["Verified picture size", "1920 × 1080"]);
  });

  it("distinguishes partial, zero, missing, unverified and not run", () => {
    const partial = report("missing", [600, 599, 1, 0, 100000000, null]);
    expect(measurements(partial)).toContainEqual(["Distinct paint rate", "59.9000 paints/s"]);
    expect(measurements(partial)).toContainEqual(["Timing", "Unverified"]);
    for (const [ticks, expected] of [
      [0, "Unverified"],
      [500000, "0.0000 paints/s"],
    ]) {
      const empty = report("cancelled", [0, 0, 0, 0, ticks, null]);
      expect(measurements(empty)).toContainEqual(["Distinct paint rate", expected]);
      expect(measurements(empty)).toContainEqual(["Verified picture size", "Missing"]);
    }
    const missing = report("timeout", null, true, false);
    expect(measurements(missing)).toContainEqual(["Transfer", "Missing"]);
    expect(measurements(missing)).toContainEqual(["Authentication", "Confirmed"]);
    expect(measurements({ reason: "configuration" })).toContainEqual(["Authentication", "Not run"]);
    expect(measurements({ reason: "invalid" })).toContainEqual(["Distinct paint rate", "Withheld"]);
  });

  it("rejects contradictory, malformed or identifying payloads", () => {
    const good = [600, 600, 0, 0, 100000000, true];
    const invalid = [
      ["complete", null],
      ["__proto__", null],
      ["connected", "private"],
      ["invalid", [false, true, true, good]],
      ["complete", [false, true, false, good]],
      ["timeout", [true, false, true, null]],
      ["complete", [false, true, true, good], "private"],
      ["decoder", [false, true, true, good]],
      ...[
        null,
        [...good, "private"],
        [600, 599, 1, 0, 100000000, true],
        [600, 600, 0, 1, 100000000, true],
        [600, 600, 0, 0, 0, true],
        [600, 600, 0, 0, Infinity, true],
        [600, 600, 0, 0, 100000000, null],
        [601, 600, 0, 0, 100000000, true],
        [600, 600, 0, 0, 100000000, "private"],
      ].map((bad) => ["complete", [false, true, true, bad]]),
    ];
    for (const reply of invalid) expect(() => readSession(reply)).toThrow();
  });
});

it("keeps receiver declines separate from ambiguous player exits", () => {
  const receiver = report("receiver", null, false, false);
  expect(outcome(receiver)[0]).toBe("Receiver failed or approval declined");
  expect(outcome(receiver)[1]).toContain("pairing");
  expect(measurements(receiver)).toContainEqual(["Authentication", "Receiver failed or declined"]);
  const interruptedTransfer = report("receiver", null, true, false);
  expect(outcome(interruptedTransfer)[0]).toBe("Receiver stopped");
  expect(measurements(interruptedTransfer)).toContainEqual(["Transfer", "Receiver stopped"]);
  for (const connected of [false, true]) {
    const interrupted = report("decoder", null, connected, false);
    expect(outcome(interrupted)[0]).toBe("Setup interrupted");
    expect(outcome(interrupted)[1]).not.toContain("adapter");
    expect(measurements(interrupted)).toContainEqual(["Verified native outputs", "Missing"]);
  }
  expect(outcome(report("decoder", null))[1]).toContain("adapter");
});
