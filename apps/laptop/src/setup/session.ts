// Wire format matches crates/session/src/launcher/window.rs. Never render raw
// responses, exception text or an unrecognized stage from the bridge.
export const progress = {
  checking: "Checking local setup",
  approval: "Waiting for approval or connection",
  connected: "Connected · receiving pictures",
  received: "Transfer complete · finishing playback",
  stopping: "Stopping both programs",
} as const;

const outcomes = {
  configuration: [
    "Setup test not run",
    "Check the approved local paths, fixture files and adapter index in the launcher settings.",
  ],
  unavailable: ["Laptop unavailable", "Close other connections and check the owner-only laptop profile."],
  launch: ["Launch failed", "Check the reviewed programs and local execution policy."],
  cleanup: [
    "Cleanup unconfirmed",
    "Stop both laptop programs and check the listener. Close this window before any new test.",
  ],
  invalid: [
    "Conflicting or invalid results",
    "Measurements withheld. Verify the reviewed binaries on both devices.",
  ],
  cancelled: [
    "Test cancelled",
    "The laptop stopped this attempt. Partial measurements cover only the work it observed.",
  ],
  timeout: [
    "Time limit reached",
    "Check the listener and local approvals. Record this as an interrupted run.",
  ],
  receiver: [
    "Receiver failed or approval declined",
    "Check approval on both devices, pairing and both copies of the test files.",
  ],
  decoder: [
    "Player stopped or failed",
    "If you did not interrupt playback, check the selected adapter and decoder test.",
  ],
  missing: [
    "Missing evidence",
    "Check the host result and both reviewed programs. This attempt is incomplete.",
  ],
  complete: [
    "Playback complete",
    "Confirm the moving counter and color bars were visible. Check the gaming PC result separately.",
  ],
} as const;

type Playback = {
  verified: number;
  paints: number;
  drops: number;
  stalls: number;
  ticks: number;
  within: boolean | null;
};

type Observations = {
  windowed: boolean;
  connected: boolean;
  received: boolean;
  playback?: Playback;
};

export type Report = { reason: keyof typeof outcomes; observations?: Observations };
export type Session =
  | { kind: "idle" | "blocked" | "halted" | "unknown" }
  | { kind: "active"; stage: keyof typeof progress }
  | { kind: "ended"; report: Report };

const count = (n: unknown, max: number): n is number =>
  typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= max;

function playbackOf(value: unknown, complete: boolean): Playback {
  if (Array.isArray(value) && value.length === 6) {
    const [verified, paints, drops, stalls, ticks, within] = value;
    if (
      count(verified, 600) &&
      count(paints, verified) &&
      verified - paints <= 1 &&
      count(drops, 600 - paints) &&
      drops >= verified - paints &&
      count(stalls, paints + 1) &&
      count(ticks, 1_200_000_000) &&
      ticks >= Math.floor(((paints + drops - 1) * 10_000_000) / 60) &&
      validTiming(within, complete, paints, stalls)
    ) {
      return { verified, paints, drops, stalls, ticks, within };
    }
  }
  throw new Error("Unusable playback counters");
}

function validTiming(within: unknown, complete: boolean, paints: number, stalls: number): boolean {
  return complete
    ? paints === 600 && typeof within === "boolean" && (!within || stalls === 0)
    : within === null;
}

export function readSession(reply: unknown): Session {
  if (!Array.isArray(reply) || reply.length !== 2 || typeof reply[0] !== "string") {
    throw new Error("Unusable setup state");
  }
  const [label, data] = reply;
  if (data === null) return readSimpleSession(label);
  return readObservedSession(label, data);
}

function readSimpleSession(label: string): Session {
  if (label === "idle" || label === "blocked" || label === "halted") return { kind: label };
  if (Object.hasOwn(progress, label)) return { kind: "active", stage: label as keyof typeof progress };
  if (["configuration", "unavailable", "launch", "cleanup", "invalid"].includes(label)) {
    return { kind: "ended", report: { reason: label as keyof typeof outcomes } };
  }
  throw new Error("Unusable setup state");
}

function readObservedSession(label: string, data: unknown): Session {
  if (
    !Array.isArray(data) ||
    data.length !== 4 ||
    !["cancelled", "timeout", "receiver", "decoder", "missing", "complete"].includes(label)
  ) {
    throw new Error("Unusable setup state");
  }
  const [windowed, connected, received, counters] = data;
  const complete = label === "complete";
  if (
    typeof windowed !== "boolean" ||
    typeof connected !== "boolean" ||
    typeof received !== "boolean" ||
    (received && !connected) ||
    !validCompletion(complete, received, counters)
  )
    throw new Error("Unusable setup state");
  const playback = counters === null ? undefined : playbackOf(counters, complete);
  return {
    kind: "ended",
    report: {
      reason: label as keyof typeof outcomes,
      observations: { windowed, connected, received, playback },
    },
  };
}

function validCompletion(complete: boolean, received: boolean, counters: unknown): boolean {
  return !complete || (received && counters !== null);
}

export function outcome(report: Report) {
  if (report.reason === "receiver" && report.observations?.connected) {
    return [
      "Receiver stopped",
      "Authentication was confirmed. Check the host result and both copies of the test files. The cause is unverified.",
    ] as const;
  }
  if (report.reason === "decoder" && !report.observations?.received) {
    return [
      "Setup interrupted",
      "The player stopped before transfer was confirmed. Check approval, pairing, the host and both copies of the test files. The cause is unverified.",
    ] as const;
  }
  if (report.reason === "complete" && report.observations?.playback?.within === false) {
    return [
      "Timing failed",
      "Playback finished outside the diagnostic limits. Record a timing failure even if all pictures appeared.",
    ] as const;
  }
  return outcomes[report.reason];
}

export function measurements(report: Report) {
  const absent = absentMeasurement(report.reason);
  return [
    ...connectionRows(report, absent),
    ...playbackRows(report, absent),
    ["Live encoding", "Not run"],
    ["Hardware, scanout and latency", "Unverified"],
  ] as const;
}

function connectionRows({ reason, observations }: Report, absent: string) {
  const requested = observations?.windowed ? "Windowed" : "Fixed";
  const failed = reason === "receiver" ? "Receiver failed or declined" : absent;
  const transfer = reason === "receiver" && observations?.connected ? "Receiver stopped" : absent;
  return [
    ["Requested view", observations ? requested : absent],
    ["Authentication", observations?.connected ? "Confirmed" : failed],
    ["Transfer", observations?.received ? "600 / 600" : transfer],
  ] as const;
}

function playbackRows({ reason, observations }: Report, absent: string) {
  const playback = observations?.playback;
  const seconds = playback ? playback.ticks / 10_000_000 : 0;
  const player = reason === "decoder" && observations?.received ? "Player stopped or failed" : absent;
  return [
    ["Verified native outputs", playback ? `${playback.verified} / 600` : player],
    ["Verified picture size", playback?.verified ? "1920 × 1080" : absent],
    ["Distinct GDI paints", playback ? `${playback.paints} / 600` : player],
    ["Local playback elapsed", playback ? `${seconds} s` : absent],
    ["Distinct paint rate", paintRate(playback, seconds, absent)],
    ["Drops · stalls", playback ? `${playback.drops} · ${playback.stalls}` : absent],
    ["Timing", timingMeasurement(playback, absent)],
  ] as const;
}

function paintRate(playback: Playback | undefined, seconds: number, absent: string): string {
  if (!playback) return absent;
  return seconds > 0 ? `${(playback.paints / seconds).toFixed(4)} paints/s` : "Unverified";
}

function absentMeasurement(reason: Report["reason"]): string {
  if (reason === "configuration" || reason === "unavailable") return "Not run";
  if (reason === "invalid" || reason === "cleanup") return "Withheld";
  return "Missing";
}

function timingMeasurement(playback: Playback | undefined, absent: string): string {
  if (playback?.within === true) return "Within limits";
  if (playback?.within === false) return "Failed · outside limits";
  return playback ? "Unverified" : absent;
}
