import { describe, expect, it } from "vitest";
import { readLive, startAction, requestLabel, type Choice, type Role } from "../src/setup/live";
import { liveMeasurements, liveOutcome } from "../src/setup/liveEvidence";

const balanced: Choice = { preset: "Balanced", save: false };
const counts = ["Balanced", false, 880, 15_000_000, 810, 15_000_000];
function result(reply: unknown, role: Role = "laptop", choice: Choice = balanced) {
  const session = readLive(reply, "live_status", role, choice);
  if (session.kind !== "ended") throw new Error();
  return session.result;
}

describe("live setup", () => {
  it("maps requests to the reviewed rates and fixed actions", () => {
    for (const [preset, rate, action] of [
      ["Balanced", 8, "balanced"],
      ["Low Latency", 5, "low_latency"],
      ["High Quality", 12, "high_quality"],
    ] as const) {
      expect(requestLabel(preset)).toBe(`${preset} · ${rate} Mbps`);
      expect(startAction({ preset, save: false })).toBe("live_" + action);
      expect(startAction({ preset, save: true })).toBe("live_save_" + action);
    }
    expect(startAction({ preset: "Saved", save: false })).toBe("live_saved");
  });

  it("reports distinct software paints and payload, separate from the requested rates", () => {
    const report = result(["complete", null, counts]);
    const rows = liveMeasurements("laptop", balanced, report);
    expect(rows).toContainEqual(["Requested preset", "Balanced · 8 Mbps"]);
    expect(rows).toContainEqual(["Transfer", "880 of 900 source ticks"]);
    expect(rows).toContainEqual(["Decode", "880 verified · 1920 × 1080"]);
    expect(rows).toContainEqual(["Software presentation", "810 of 880 painted"]);
    expect(rows).toContainEqual(["Distinct paint rate", "54.00 paints/s"]);
    expect(rows).toContainEqual(["Measured payload rate", "8.000 Mbps"]);
    expect(rows).toContainEqual(["Hardware, display rate and latency", "Unverified"]);
  });

  it("never substitutes a target or a host inference for missing metrics", () => {
    const report = result(["complete", null, [...counts.slice(0, 5), null]]);
    const rows = liveMeasurements("laptop", balanced, report);
    expect(rows).toContainEqual(["Distinct paint rate", "Unverified"]);
    expect(rows).toContainEqual(["Measured payload rate", "Unverified"]);
    const host = result(["complete", null, [...counts.slice(0, 4), null, 15_000_000]], "host");
    expect(liveMeasurements("host", balanced, host)).toContainEqual(["Software presentation", "Unverified"]);
  });

  it("rejects extra fields, stale results and impossible approvals or counters", () => {
    const bad = [
      null,
      ["__proto__", null, null],
      ["idle", null, null],
      ["failed", ["__proto__", "retry"], null],
      ["failed", "connection", null],
      ["failed", ["connection", "retry", "private"], null],
      ["failed", ["connection", "automatic"], null],
      ["failed", ["approval", "retry"], null],
      ["failed", ["decode", "retry"], null],
      ["timeout", ["approval", "retry"], null],
      ["failed", ["decode", "saved"], counts],
      ["cancelled", null, counts],
      ["complete", "transfer", counts],
      ["failed", ["save", "none"], null],
      ["failed", ["encode", "none"], null],
      ["complete", null, counts, "private"],
      ...[
        null,
        [...counts, "private"],
        ["High Quality", ...counts.slice(1)],
        ["__proto__", ...counts.slice(1)],
        ["Balanced", true, ...counts.slice(2)],
        ["Balanced", false, 901, 10_000, 1, 1],
        ["Balanced", false, 1, 1_048_577, 1, 1],
        ["Balanced", false, 1, 1, 2, 1],
        ...[null, 0, 1.5, Infinity].map((paint) => ["Balanced", false, 2, 2, paint, 1]),
        ...[0, 120_000_001, NaN, ""].map((time) => [...counts.slice(0, 5), time]),
      ].map((value) => ["complete", null, value]),
    ];
    for (const reply of bad) expect(() => result(reply)).toThrow();
    expect(() => result(["complete", null, counts], "host")).toThrow();
    expect(() => readLive(["running", null, null], "live_stop", "laptop", balanced)).toThrow();
  });

  it("keeps unavailable approval, a timed out transfer and a save failure distinct", () => {
    const approval = result(["failed", ["approval", "none"], null]);
    expect(liveMeasurements("laptop", balanced, approval)).toContainEqual(["Paired connection", "Not run"]);
    const transfer = result(["timeout", ["transfer", "retry"], null]);
    expect(liveOutcome(transfer)[0]).toContain("Time limit");
    expect(liveMeasurements("laptop", balanced, transfer)).toContainEqual(["Transfer", "Timed out"]);
    const save = result(["failed", ["save", "none"], null], "laptop", { preset: "Balanced", save: true });
    expect(liveOutcome(save)[0]).toBe("Test finished without saving");
    expect(liveMeasurements("laptop", balanced, save)).toContainEqual(["Distinct paint rate", "Unverified"]);
  });

  it("accepts only a first reviewed interruption and the authorized role", () => {
    const retry = ["failed", ["connection", "retry"], null];
    const restore = ["failed", ["decode", "saved"], null];
    for (const role of ["laptop", "host"] as const) {
      expect(result(retry, role)).toMatchObject({ stage: "connection", recovery: "retry" });
      for (const action of ["live_stop", "live_retry", "live_retry_saved", "live_clear"] as const) {
        expect(() => readLive(retry, action, role, balanced)).toThrow();
      }
      expect(() => readLive(retry, "live_status", role, balanced, true)).toThrow();
    }
    expect(result(restore)).toMatchObject({ recovery: "saved" });
    expect(() => result(restore, "host")).toThrow();
    expect(() => result(restore, "laptop", { preset: "Saved", save: false })).toThrow();
    expect(() => readLive(["complete", null, counts], "live_clear", "laptop", balanced)).toThrow();
  });

  it("only calls a stage failed at the recorded interruption and leaves unknown evidence unverified", () => {
    const early = result(["failed", ["connection", "retry"], null]);
    const rows = liveMeasurements("laptop", balanced, early);
    expect(rows).toContainEqual(["Paired connection", "Failed"]);
    expect(rows).toContainEqual(["Live encoding", "Not run"]);
    expect(rows).toContainEqual(["Decode", "Not run"]);
    const late = result(["failed", ["decode", "saved"], null]);
    const lateRows = liveMeasurements("laptop", balanced, late);
    expect(lateRows).toContainEqual(["Decode", "Failed"]);
    expect(lateRows).toContainEqual(["Transfer", "Unverified"]);
    expect(lateRows).toContainEqual(["Software presentation", "Unverified"]);
    expect(lateRows).toContainEqual(["Distinct paint rate", "Unverified"]);
    const withdrawn = result(["timeout", ["transfer", "revoked"], null]);
    expect(liveOutcome(withdrawn)[0]).toContain("revoked");
    expect(liveOutcome(withdrawn)[1]).toContain("Time limit reached");
  });
});
