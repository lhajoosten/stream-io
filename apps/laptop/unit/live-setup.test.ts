import { describe, expect, it } from "vitest";
import { readLive, startAction, requestLabel, type Choice, type Role } from "../src/setup/live";
import {
  connectionMeasurements,
  dxgiMeasurements,
  interruptedSteps,
  liveMeasurements,
  liveOutcome,
} from "../src/setup/liveEvidence";

const balanced: Choice = { preset: "Balanced", save: false, presenter: "gdi" };
const gpu: Choice = { ...balanced, presenter: "d3d11" };
const network = [17_325, 891, 880, 721, 17_201, 17_699];
const counts = [
  "Balanced",
  false,
  880,
  15_000_000,
  ["gdi", 810, 14_000_000, null, 18_888, null],
  15_000_000,
  network,
  0,
  567,
  [10, 4],
];
function reply(
  local: unknown,
  time: number | null = 15_000_000,
  metrics: unknown = network,
  bytes: unknown = 0,
  { rtt = null, engine = null }: { rtt?: unknown; engine?: unknown } = {},
) {
  return ["complete", null, [...counts.slice(0, 4), local, time, metrics, bytes, rtt, engine]];
}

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
      expect(startAction({ ...balanced, preset, save: false })).toBe("live_" + action);
      expect(startAction({ ...balanced, preset, save: true })).toBe("live_save_" + action);
      expect(startAction({ ...gpu, preset, save: false })).toBe(`live_${action}_d3d11`);
      expect(startAction({ ...gpu, preset, save: true })).toBe(`live_save_${action}_d3d11`);
    }
    expect(startAction({ ...balanced, preset: "Saved", save: false })).toBe("live_saved");
    expect(startAction({ ...gpu, preset: "Saved", save: false })).toBe("live_saved_d3d11");
  });

  it("only credits the presenter that the laptop chose and the native result confirmed", () => {
    const submission = ["d3d11", 810, 14_000_000, [35, 18, 12, 4, 1, 0], 24_123, [832, 21, 12, 785, 764, 3]];
    const dxgi = reply(submission);
    const rows = liveMeasurements("laptop", gpu, result(dxgi, "laptop", gpu));
    expect(rows).toContainEqual(["DXGI submissions", "810 of 880 accepted"]);
    expect(rows).toContainEqual(["Submission rate · full test", "54.00 submissions/s"]);
    expect(rows).toContainEqual(["Active submission rate", "57.79 submissions/s"]);
    expect(rows).toContainEqual(["Submission gap p95", "24.123 ms"]);
    expect(rows).toContainEqual(["Screen FPS and display latency", "Unverified"]);
    expect(JSON.stringify(rows)).not.toContain("paint");
    const untimed = result(reply(submission, null), "laptop", gpu);
    expect(liveMeasurements("laptop", gpu, untimed)).toContainEqual([
      "Submission rate · full test",
      "Unverified",
    ]);
    expect(liveMeasurements("laptop", gpu, untimed)).toContainEqual([
      "Active submission rate",
      "57.79 submissions/s",
    ]);
    expect(() => result(dxgi)).toThrow();
    expect(() => result(dxgi, "host")).toThrow();
    for (const local of [
      810,
      null,
      ["gdi", 810, 14_000_000, null, 18_888, null],
      ["d3d11", 0, null, null, null, null],
      ["d3d11", 881, null, null, null, null],
      ["d3d11", 1, "private"],
    ]) {
      expect(() => result(reply(local), "laptop", gpu)).toThrow();
    }
  });

  it("keeps matched DXGI refresh gaps distinct from submission gaps and readiness counts", () => {
    const misses = [35, 18, 12, 4, 1, 0];
    const read = (stats: unknown, gap: unknown = 19_444) =>
      result(reply(["d3d11", 810, 14_000_000, misses, gap, stats]), "laptop", gpu);
    for (const [observed, intervals, refresh, label] of [
      [0, 0, 0, "Unavailable"],
      [2, 0, 0, "Unavailable"],
      [2, 1, 1, "1 refresh period"],
      [810, 809, 3, "3 refresh periods"],
    ] as const) {
      const report = read([0, 0, 35, observed, intervals, refresh]);
      if (report.reason !== "complete" || !report.presentation) throw new Error();
      expect(dxgiMeasurements(report.presentation)).toEqual([
        ["Matched video presents", `${observed} of 810 accepted`],
        ["Valid gaps", String(intervals)],
        ["Refresh gap p95", label],
        ["Slot wait p95", "0.000 ms"],
      ]);
    }
    for (const bad of [
      [0, 0, 0, 0, 0],
      [0, 0, 0, 0, 0, 0, "private"],
      [-1, 0, 0, 0, 0, 0],
      [30_000_001, 0, 0, 0, 0, 0],
      [0, 30, 6, 2, 1, 1],
      [0, 0, 0, 811, 1, 1],
      [0, 0, 0, 2, 2, 1],
      [0, 0, 0, 2, 1, 0],
      [0, 0, 0, 1, 0, 1],
      [0, 0, 0, 2, 1, 4294967296],
    ])
      expect(() => read(bad)).toThrow();
    for (const gap of [null, 14_000_001, -1, 0.1, "private"]) expect(() => read(null, gap)).toThrow();
    expect(() => result(reply(["gdi", 1, null, null, 0, null]))).toThrow();
    expect(() => result(reply(["gdi", 1, null, null, null, [0, 0, 0, 0, 0, 0]]))).toThrow();
  });

  it("requires six whole GPU miss counts that account for every unaccepted picture", () => {
    const misses = [35, 18, 12, 4, 1, 0];
    expect(() => result(reply(["gdi", 810, null, misses, null, null]))).toThrow();
    for (const bad of [
      "private",
      misses.slice(1),
      [...misses, 0],
      [69, 0, 0, 0, 0, 0],
      [71, 0, 0, 0, 0, 0],
      [71, -1, 0, 0, 0, 0],
      [69.5, 0.5, 0, 0, 0, 0],
      ["70", 0, 0, 0, 0, 0],
      [70, 0, 0, 0, 0, null],
    ]) {
      expect(() => result(reply(["d3d11", 810, null, bad, null, null]), "laptop", gpu)).toThrow();
    }
  });

  it("requires a positive active span within the measured test and at least two successes", () => {
    for (const span of [0, -1, 1.5, NaN, 15_000_001, "private"]) {
      expect(() => result(reply(["gdi", 810, span, null, 0, null]))).toThrow();
    }
    expect(() => result(reply(["gdi", 810, 120_000_001, null, 0, null], null))).toThrow();
    expect(() => result(reply(["gdi", 1, 1, null, 0, null]))).toThrow();
    for (const paints of [1, 810]) {
      const report = result(reply(["gdi", paints, null, null, null, null]));
      expect(liveMeasurements("laptop", balanced, report)).toContainEqual([
        "Active paint rate",
        "Unavailable",
      ]);
    }
  });

  it("limits GPU failure codes to opted-in tests without counts, retry or diagnostics", () => {
    for (const reason of ["d3d11_unavailable", "d3d11_device_lost"]) {
      const failure = [reason, null, null];
      expect(() => result(failure)).toThrow();
      expect(() => result(failure, "host", gpu)).toThrow();
      expect(() => result([reason, ["decode", "retry"], null], "laptop", gpu)).toThrow();
      expect(() => result([reason, null, counts], "laptop", gpu)).toThrow();
      const report = result(failure, "laptop", gpu);
      expect(liveMeasurements("laptop", gpu, report)).toContainEqual(["DXGI submissions", "Unverified"]);
      expect(liveOutcome(report)[1]).toContain("fresh approval");
    }
  });

  it("reports distinct software paints and payload, separate from the requested rates", () => {
    const report = result(["complete", null, counts]);
    const rows = liveMeasurements("laptop", balanced, report);
    expect(rows).toContainEqual(["Requested preset", "Balanced · 8 Mbps"]);
    expect(rows).toContainEqual(["Transfer", "880 of 900 source ticks"]);
    expect(rows).toContainEqual(["Decode", "880 verified · 1920 × 1080"]);
    expect(rows).toContainEqual(["Software presentation", "810 of 880 painted"]);
    expect(rows).toContainEqual(["Paint rate · full test", "54.00 paints/s"]);
    expect(rows).toContainEqual(["Active paint rate", "57.79 paints/s"]);
    expect(rows).toContainEqual(["Paint gap p95", "18.888 ms"]);
    expect(rows).toContainEqual(["GPU video decode", "4 of 10 samples active"]);
    expect(rows).toContainEqual(["Measured payload rate", "8.000 Mbps"]);
    expect(rows).toContainEqual(["Screen FPS and display latency", "Unverified"]);
  });

  it("shows app timing separately from the local TCP estimate and engine evidence", () => {
    const measured = result(["complete", null, counts]);
    if (measured.reason !== "complete") throw new Error();
    expect(connectionMeasurements(measured)).toEqual([
      ["Picture exchange latency p95", "17.325 ms"],
      ["Decoder handoff p95", "0.721 ms"],
      ["Send gap p95", "17.201 ms"],
      ["Arrival gap p95", "17.699 ms"],
      ["Arrival jitter p95", "0.891 ms"],
      ["Local TCP RTT snapshot", "0.567 ms"],
      ["Local TCP bytes retransmitted", "0"],
      ["Packet loss (%)", "Unavailable"],
    ]);
    const host = result(reply(null, null, null, null, { rtt: 900, engine: [5, 0] }), "host");
    if (host.reason !== "complete") throw new Error();
    expect(connectionMeasurements(host)).toContainEqual(["Local TCP RTT snapshot", "0.900 ms"]);
    expect(liveMeasurements("host", balanced, host)).toContainEqual([
      "GPU video encode",
      "0 of 5 samples active",
    ]);
    for (const rtt of [0, -1, 4294967296, 1.5, "private"]) {
      expect(() => result(reply(null, null, null, null, { rtt }), "host")).toThrow();
    }
    for (const samples of [[0, 0], [1, 2], [4, -1], [4, 2.5], [4, 2, "private"], "private"]) {
      expect(() => result(reply(null, null, null, null, { engine: samples }), "host")).toThrow();
    }
  });

  it("never substitutes a target or a host inference for missing metrics", () => {
    const report = result(reply(counts[4], null));
    const rows = liveMeasurements("laptop", balanced, report);
    expect(rows).toContainEqual(["Paint rate · full test", "Unverified"]);
    expect(rows).toContainEqual(["Measured payload rate", "Unverified"]);
    const host = result(reply(null), "host");
    expect(liveMeasurements("host", balanced, host)).toContainEqual(["Laptop presentation", "Unverified"]);
  });

  it("reports local TCP counters independently of picture timing and never estimates packet loss", () => {
    for (const [metrics, bytes, exchange, jitter, resent] of [
      [network, 0, "17.325 ms", "0.891 ms", "0"],
      [[0, 0, 880, 0, 0, 0], null, "0.000 ms", "0.000 ms", "Unavailable"],
      [null, 4294967295, "Unavailable", "Unavailable", "4294967295"],
    ] as const) {
      const report = result(reply(null, null, metrics, bytes), "host");
      if (report.reason !== "complete") throw new Error();
      const rows = Object.fromEntries(connectionMeasurements(report));
      expect(rows["Picture exchange latency p95"]).toBe(exchange);
      expect(rows["Arrival jitter p95"]).toBe(jitter);
      expect(rows["Local TCP bytes retransmitted"]).toBe(resent);
      expect(rows["Packet loss (%)"]).toBe("Unavailable");
      expect(rows["Local TCP RTT snapshot"]).toBe("Unavailable");
    }
  });

  it("rejects malformed or contradictory connection measurements", () => {
    for (const bad of [
      [],
      [...network, "private"],
      [0, 0, 880, null, 0, 0],
      [0, 0, 880, 0, -1, 0],
      [0, 0, 880, 0, 0, "private"],
      [0, 0, 880, 0, 0, null],
      [0, 0, 879, 0, 0, 0],
      [0, null, 880, 0, 0, 0],
      [-1, 0, 880, 0, 0, 0],
      [0, "private", 880, 0, 0, 0],
      [0, 0.1, 880, 0, 0, 0],
      [NaN, 0, 880, 0, 0, 0],
      [120_000_001, 0, 880, 0, 0, 0],
    ])
      expect(() => result(reply(null, null, bad), "host")).toThrow();
    for (const bytes of [-1, 4294967296, 1.5, Infinity, "private"]) {
      expect(() => result(reply(null, null, network, bytes), "host")).toThrow();
    }
    const single = ["Balanced", false, 1, 123, null, null, [0, 0, 1, 0, null, null], 0, null, null];
    expect(() => result(["complete", null, single], "host")).toThrow();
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
        ["Balanced", false, 901, 10_000, ["gdi", 1, null, null, null, null], 1, null, null, null, null],
        ["Balanced", false, 1, 1_048_577, ["gdi", 1, null, null, null, null], 1, null, null, null, null],
        ["Balanced", false, 1, 1, ["gdi", 2, null, null, null, null], 1, null, null, null, null],
        ...[null, 0, 1.5, Infinity].map((paint) => [
          "Balanced",
          false,
          2,
          2,
          ["gdi", paint, null, null, null, null],
          1,
          null,
          null,
          null,
          null,
        ]),
        ...[0, 120_000_001, NaN, ""].map((time) => [...counts.slice(0, 5), time, null, null, null, null]),
      ].map((value) => ["complete", null, value]),
    ];
    for (const reply of bad) expect(() => result(reply)).toThrow();
    expect(() => result(["complete", null, counts], "host")).toThrow();
    expect(() => readLive(["running", null, null], "live_stop", "laptop", balanced)).toThrow();
  });

  it("accepts laptop-only terminal replies only for their selected presenter", () => {
    expect(result(["viewer", null, null])).toEqual({ reason: "viewer" });
    expect(() => result(["viewer", null, null], "host")).toThrow();
    for (const reason of ["d3d11_unavailable", "d3d11_device_lost"] as const) {
      expect(result([reason, null, null], "laptop", gpu)).toEqual({ reason });
      expect(() => result([reason, null, null])).toThrow();
      expect(() => result([reason, null, null], "host", gpu)).toThrow();
    }
  });

  it("keeps unavailable approval, a timed out transfer and a save failure distinct", () => {
    const approval = result(["failed", ["approval", "none"], null]);
    expect(liveMeasurements("laptop", balanced, approval)).toContainEqual(["Paired connection", "Not run"]);
    const transfer = result(["timeout", ["transfer", "retry"], null]);
    expect(liveOutcome(transfer)[0]).toContain("Time limit");
    expect(liveMeasurements("laptop", balanced, transfer)).toContainEqual(["Transfer", "Timed out"]);
    const save = result(["failed", ["save", "none"], null], "laptop", { ...balanced, save: true });
    expect(liveOutcome(save)[0]).toBe("Test finished without saving");
    expect(liveMeasurements("laptop", balanced, save)).toContainEqual([
      "Paint rate · full test",
      "Unverified",
    ]);
  });

  it("reports local progress without inferring frame counts, peer results or playback", () => {
    for (const [role, stage, step, last, confirmed] of [
      ["host", "encode", "encoder_read", null, "Paired connection"],
      ["host", "encode", "encoder_drain", "encoder_read", "Encoder output read"],
      ["host", "transfer", "send", "ack", "Picture acknowledgement received"],
      ["host", "transfer", "ack", "send", "Data sent"],
      ["host", "transfer", "drain_ack", "send", "Data sent"],
      ["host", "completion", "close", "drain_ack", "Final playback acknowledgement received"],
      ["laptop", "transfer", "receive", null, "Paired connection"],
      ["laptop", "decode", "decoder_write", "receive", "Data received"],
      ["laptop", "decode", "decoder_drain", "decoder_write", "Decoder pipe write completed"],
      ["laptop", "transfer", "reply", "decoder_drain", "Decoder finished"],
      ["laptop", "completion", "close", "reply", "Acknowledgement sent"],
    ] as const) {
      const report = result(["timeout", [stage, "retry", ["inactivity", step, last]], null], role);
      expect(liveOutcome(report)[0]).toBe("5-second inactivity limit reached");
      const rows = Object.fromEntries(liveMeasurements(role, balanced, report));
      expect(rows["Last confirmed local step"]).toBe(confirmed);
      expect(rows["Paired connection"]).toBe("Confirmed");
      expect(rows["Other device’s result"]).toBe("Unverified");
      expect(rows["Transfer"]).toBe(stage === "transfer" ? "Timed out" : "Unverified");
      expect(rows["Decode"]).toBe(stage === "decode" ? "Timed out" : "Unverified");
      for (const label of [
        role === "host" ? "Laptop presentation" : "Software presentation",
        role === "host" ? "Presentation rate" : "Paint rate · full test",
        "Measured payload rate",
        "Laptop test interval",
        "Screen FPS and display latency",
      ])
        expect(rows[label]).toBe("Unverified");
    }
  });

  it("explains a late playback timeout from each device’s local evidence", () => {
    const host = result(
      ["timeout", ["transfer", "retry", ["inactivity", "drain_ack", "send"]], null],
      "host",
    );
    expect(liveOutcome(host)[1]).toContain("Check the laptop result for a decode timeout");
    expect(interruptedSteps.decoder_write).toContain("waiting for room in the decoder or sending it data");
    for (const operation of ["decoder_write", "decoder_drain"]) {
      const laptop = result([
        "timeout",
        ["decode", "retry", ["inactivity", operation, "decoder_write"]],
        null,
      ]);
      expect(liveOutcome(laptop)[1]).toContain("The cause is unknown");
      expect(liveMeasurements("laptop", balanced, laptop)).toContainEqual([
        "Last confirmed local step",
        "Decoder pipe write completed",
      ]);
    }
  });

  it("distinguishes total, socket, unknown and non-timeout interruptions and respects revocation", () => {
    const report = (limit: string | null, recovery = "retry") =>
      result([limit ? "timeout" : "failed", ["transfer", recovery, [limit, "ack", "send"]], null], "host");
    expect(liveOutcome(report("total"))[0]).toBe("30-second total limit reached");
    expect(liveOutcome(report("socket"))[0]).toBe("Network operation timed out");
    expect(liveOutcome(report(null))[0]).toBe("Transfer interrupted");
    expect(liveOutcome(report("total", "revoked"))[0]).toBe("Access revoked on this device");
    const unknown = result(["timeout", ["transfer", "none", null], null]);
    expect(liveOutcome(unknown)[0]).toBe("Time limit reached · Transfer interrupted");
    expect(liveMeasurements("laptop", balanced, unknown)).toContainEqual(["Paired connection", "Unverified"]);
  });

  it("rejects malformed, cross-role or inconsistent interruption details", () => {
    for (const observation of [
      undefined,
      ["inactivity", "decoder_write"],
      ["inactivity", "decoder_write", "receive", "private"],
      ["inactivity", "__proto__", null],
      ["inactivity", "decoder_write", "constructor"],
      ["inactivity", "decoder_write", "close"],
      ["inactivity", "decoder_write", "ack"],
      ["inactivity", "encoder_read", null],
      ["inactivity", "receive", null],
      ["socket", "decoder_write", "receive"],
      ["private", "decoder_write", "receive"],
      [null, "decoder_write", "receive"],
    ])
      expect(() => result(["timeout", ["decode", "retry", observation], null])).toThrow();
    expect(() => result(["timeout", ["transfer", "retry", ["total", "send", null]], null])).toThrow();
    expect(() =>
      result(["failed", ["decode", "saved", ["total", "decoder_write", "receive"]], null]),
    ).toThrow();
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
    expect(() => result(restore, "laptop", { ...balanced, preset: "Saved", save: false })).toThrow();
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
    expect(lateRows).toContainEqual(["Paint rate · full test", "Unverified"]);
    const withdrawn = result(["timeout", ["transfer", "revoked"], null]);
    expect(liveOutcome(withdrawn)[0]).toContain("revoked");
    expect(liveOutcome(withdrawn)[1]).toContain("Time limit reached");
  });
});
