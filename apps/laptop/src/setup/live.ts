export const profiles = {
  Balanced: {
    rate: 8,
    detail: "A middle ground for detail and network use.",
    start: "live_balanced",
    save: "live_save_balanced",
  },
  "Low Latency": {
    rate: 5,
    detail: "Sends less data. Fine detail may suffer.",
    start: "live_low_latency",
    save: "live_save_low_latency",
  },
  "High Quality": {
    rate: 12,
    detail: "Allows more detail. A busy network may struggle.",
    start: "live_high_quality",
    save: "live_save_high_quality",
  },
} as const;

export type Role = "host" | "laptop";
export type Profile = keyof typeof profiles;
export const presenters = { gdi: "GDI (reference)", d3d11: "D3D11 (experimental)" } as const;
type Presenter = keyof typeof presenters;
export type Choice = { presenter: Presenter } & (
  | { preset: Profile; save: boolean }
  | { preset: "Saved"; save: false }
);
type Start = (typeof profiles)[Profile]["start" | "save"] | "live_saved";
export type LiveAction =
  | Start
  | `${Start}_d3d11`
  | "live_retry"
  | "live_retry_saved"
  | "live_status"
  | "live_stop"
  | "live_clear";

export function startAction(choice: Choice): LiveAction {
  const action =
    choice.preset === "Saved" ? "live_saved" : profiles[choice.preset][choice.save ? "save" : "start"];
  return choice.presenter === "d3d11" ? `${action}_d3d11` : action;
}

export function requestLabel(preset: Choice["preset"]) {
  return preset === "Saved" ? preset : `${preset} · ${profiles[preset].rate} Mbps`;
}

export const stages = {
  approval: [
    "Approval unavailable or declined",
    "Check pairing and local permission. A saved choice must belong to this pair.",
  ],
  setup: [
    "Local setup interrupted",
    "Check the approved program, its SHA-256 pin and the adapter on this device.",
  ],
  connection: [
    "Connection interrupted",
    "Check the private LAN and pairing. Start the gaming PC first with the same preset.",
  ],
  encode: ["Encoding interrupted", "Check the encoder and selected adapter on the gaming PC."],
  transfer: [
    "Transfer interrupted",
    "Check both results and the private LAN. A lost connection alone cannot explain why the test stopped.",
  ],
  decode: [
    "Playback interrupted",
    "Check the laptop decoder and selected adapter. Keep the player visible during the test.",
  ],
  completion: [
    "Final checks interrupted",
    "Compare both results. The devices did not confirm a clean finish here.",
  ],
  save: [
    "Test finished without saving",
    "Check the laptop’s local pairing folder. No measurements were returned.",
  ],
} as const;

type Stage = keyof typeof stages;
type Recovery = "none" | "retry" | "saved" | "revoked" | "unverified";

// Only the interrupted operation and the last completed one cross the
// bridge. Neither is a frame count or a report from the other device.
const operations = {
  encoder_read: ["host", "encode"],
  encoder_drain: ["host", "encode"],
  send: ["host", "transfer"],
  ack: ["host", "transfer"],
  drain_ack: ["host", "transfer"],
  receive: ["laptop", "transfer"],
  reply: ["laptop", "transfer"],
  decoder_write: ["laptop", "decode"],
  decoder_drain: ["laptop", "decode"],
  close: ["both", "completion"],
} as const;
export type Operation = keyof typeof operations;
type Observation = {
  limit: "inactivity" | "total" | "socket" | null;
  step: Operation;
  last: Exclude<Operation, "close"> | null;
};

function localOperation(value: unknown, role: Role): value is Operation {
  if (typeof value !== "string" || !Object.hasOwn(operations, value)) return false;
  const [owner] = operations[value as Operation];
  return owner === "both" || owner === role;
}

function readObservation(value: unknown, role: Role, stage: Stage, timeout: boolean): Observation | null {
  if (value === null) return null;
  if (!Array.isArray(value) || value.length !== 3) throw new Error();
  const [limit, step, last] = value;
  if (
    localOperation(step, role) &&
    operations[step][1] === stage &&
    (last === null || (localOperation(last, role) && last !== "close")) &&
    validLimit(limit, stage, timeout)
  ) {
    return { limit, step, last };
  }
  throw new Error();
}

function validLimit(limit: unknown, stage: Stage, timeout: boolean): limit is Observation["limit"] {
  if (!timeout) return limit === null;
  return (
    limit === "inactivity" ||
    limit === "total" ||
    (limit === "socket" && (stage === "transfer" || stage === "completion"))
  );
}

// Order matches the aggregate counters in setup_window/control.rs.
export const gpuMissLabels = [
  "Slot not ready",
  "DXGI busy",
  "Occluded",
  "Hidden",
  "Superseded",
  "Other",
] as const;

type Dxgi = {
  waitUs: number;
  expired: number;
  wakeLimit: number;
  observed: number;
  intervals: number;
  refreshP95: number;
};

type Presentation = {
  presenter: Presenter;
  count: number;
  activeUs: number | null;
  misses: number[] | null;
  gapUs: number | null;
  dxgi: Dxgi | null;
};

type Network = {
  exchangeUs: number;
  jitterUs: number | null;
  samples: number;
  handoffUs: number;
  sendGapUs: number | null;
  arrivalGapUs: number | null;
};

type Engine = { samples: number; active: number };

export type LiveResult =
  | {
      reason: "complete";
      preset: Profile;
      saved: boolean;
      frames: number;
      bytes: number;
      presentation: Presentation | null;
      elapsedUs: number | null;
      network: Network | null;
      retransmittedBytes: number | null;
      tcpRttUs: number | null;
      engine: Engine | null;
    }
  | { reason: "failed" | "timeout"; stage: Stage; recovery: Recovery; observation: Observation | null }
  | {
      reason:
        | "cleanup"
        | "cancelled"
        | "viewer"
        | "launch"
        | "halted"
        | "d3d11_unavailable"
        | "d3d11_device_lost";
    };

export type LiveSession =
  | { kind: "idle" | "unknown" | "clearing" }
  | { kind: "active"; stopping: boolean }
  | { kind: "ended"; result: LiveResult };

function count(value: unknown, max: number): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= max;
}

function counter(value: unknown, max: number): value is number {
  return value === 0 || count(value, max);
}

function readEngine(value: unknown): Engine | null {
  if (value === null) return null;
  if (!Array.isArray(value) || value.length !== 2) throw new Error();
  const [samples, active] = value;
  if (!count(samples, 0xffff_ffff) || !counter(active, samples)) throw new Error();
  return { samples, active };
}

const maxIntervalUs = 120_000_000;

function readNetwork(value: unknown, frames: number): Network | null {
  if (value === null) return null;
  if (!Array.isArray(value) || value.length !== 6) throw new Error();
  const [exchangeUs, jitterUs, samples, handoffUs, sendGapUs, arrivalGapUs] = value;
  if (
    samples !== frames ||
    !counter(exchangeUs, maxIntervalUs) ||
    !counter(handoffUs, maxIntervalUs) ||
    ![jitterUs, sendGapUs, arrivalGapUs].every((us) =>
      frames === 1 ? us === null : counter(us, maxIntervalUs),
    )
  ) {
    throw new Error();
  }
  return { exchangeUs, jitterUs, samples, handoffUs, sendGapUs, arrivalGapUs };
}

function readDxgi(value: unknown, accepted: number, readiness: number | undefined): Dxgi | null {
  if (value === null) return null;
  if (readiness === undefined || !Array.isArray(value) || value.length !== 6) throw new Error();
  const [waitUs, expired, wakeLimit, observed, intervals, refreshP95] = value;
  if (
    !counter(waitUs, 30_000_000) ||
    !counter(expired, readiness) ||
    !counter(wakeLimit, readiness - expired) ||
    !counter(observed, accepted) ||
    !counter(intervals, Math.max(observed - 1, 0)) ||
    (intervals === 0 ? refreshP95 !== 0 : !count(refreshP95, 0xffff_ffff))
  ) {
    throw new Error();
  }
  return { waitUs, expired, wakeLimit, observed, intervals, refreshP95 };
}

function readPresentation(value: unknown, presenter: Presenter, frames: number): Presentation {
  if (!Array.isArray(value) || value.length !== 6 || value[0] !== presenter) throw new Error();
  const [, successes, activeUs, misses, gapUs, stats] = value;
  if (
    !count(successes, frames) ||
    (activeUs !== null && (successes < 2 || !count(activeUs, maxIntervalUs))) ||
    !validPresentationGap(gapUs, activeUs, successes)
  ) {
    throw new Error();
  }
  validateMisses(misses, presenter, frames - successes);
  const dxgi = readDxgi(stats, successes, misses?.[0]);
  return { presenter, count: successes, activeUs, misses, gapUs, dxgi };
}

function validPresentationGap(gapUs: unknown, activeUs: number | null, successes: number): boolean {
  return gapUs === null ? activeUs === null : successes >= 2 && counter(gapUs, activeUs ?? 0);
}

function validateMisses(misses: unknown, presenter: Presenter, remaining: number): void {
  if (misses === null) return;
  if (presenter !== "d3d11" || !Array.isArray(misses) || misses.length !== gpuMissLabels.length)
    throw new Error();
  for (const missed of misses) {
    if (!counter(missed, remaining)) throw new Error();
    remaining -= missed;
  }
  if (remaining !== 0) throw new Error();
}

// Match only the fixed tuples in setup_window/control.rs. Reject extra
// fields and never render bridge text, diagnostics or command names.
export function readLive(
  reply: unknown,
  action: LiveAction,
  role: Role,
  choice: Choice,
  recoveryBlocked = false,
): LiveSession {
  if (!Array.isArray(reply) || reply.length !== 3) throw new Error();
  const [reason, detail, data] = reply;
  const context = { action, role, choice, recoveryBlocked };
  if (action === "live_clear") return readCleared(reason, detail, data);
  if (detail === null && data === null) return readSimple(reason, context);
  if ((reason === "failed" || reason === "timeout") && data === null) {
    return readFailure(reason, detail, context);
  }
  if (reason === "complete" && detail === null) return readComplete(data, context);
  throw new Error();
}

function readCleared(reason: unknown, detail: unknown, data: unknown): LiveSession {
  if (reason === "idle" && detail === null && data === null) return { kind: "idle" };
  throw new Error();
}

type ReadContext = { action: LiveAction; role: Role; choice: Choice; recoveryBlocked: boolean };

function readSimple(reason: unknown, { action, role, choice }: ReadContext): LiveSession {
  if (reason === "stopping" || (reason === "running" && action !== "live_stop")) {
    return { kind: "active", stopping: reason === "stopping" };
  }
  if (reason === "cleanup" || reason === "cancelled" || reason === "launch" || reason === "halted") {
    return { kind: "ended", result: { reason } };
  }
  if (isLaptopReason(reason, role, choice)) {
    return { kind: "ended", result: { reason } };
  }
  throw new Error();
}

function isLaptopReason(
  reason: unknown,
  role: Role,
  choice: Choice,
): reason is "viewer" | "d3d11_unavailable" | "d3d11_device_lost" {
  return (
    role === "laptop" &&
    (reason === "viewer" ||
      (choice.presenter === "d3d11" && (reason === "d3d11_unavailable" || reason === "d3d11_device_lost")))
  );
}

function validStage(
  stage: unknown,
  reason: "failed" | "timeout",
  { role, choice }: ReadContext,
): stage is Stage {
  if (typeof stage !== "string" || !Object.hasOwn(stages, stage)) return false;
  if (stage === "save" && !(role === "laptop" && choice.save && reason === "failed")) return false;
  if (stage === "decode" && role !== "laptop") return false;
  if (stage === "encode" && role !== "host") return false;
  return stage !== "approval" || reason === "failed";
}

function validRecovery(
  recovery: unknown,
  stage: Stage,
  reason: "failed" | "timeout",
  context: ReadContext,
): recovery is Recovery {
  if (recovery === "none" || recovery === "revoked" || recovery === "unverified") return true;
  const { action, role, choice, recoveryBlocked } = context;
  if (recoveryBlocked || !reviewAllowed(action, stage)) return false;
  const repeat = reason === "timeout" || stage === "connection" || stage === "transfer";
  if (repeat) return recovery === "retry";
  return recovery === "saved" && role === "laptop" && choice.preset !== "Saved";
}

function reviewAllowed(action: LiveAction, stage: Stage): boolean {
  return (
    action !== "live_stop" &&
    action !== "live_retry" &&
    action !== "live_retry_saved" &&
    stage !== "approval" &&
    stage !== "save"
  );
}

function readFailure(reason: "failed" | "timeout", detail: unknown, context: ReadContext): LiveSession {
  if (!Array.isArray(detail) || (detail.length !== 2 && detail.length !== 3)) throw new Error();
  const [stage, recovery] = detail;
  if (!validStage(stage, reason, context) || !validRecovery(recovery, stage, reason, context))
    throw new Error();
  // Older workers reported only the stage and recovery policy.
  const observation = readObservation(
    detail.length === 2 ? null : detail[2],
    context.role,
    stage,
    reason === "timeout",
  );
  return { kind: "ended", result: { reason, stage, recovery, observation } };
}

function readComplete(data: unknown, context: ReadContext): LiveSession {
  const { role, choice } = context;
  if (!Array.isArray(data) || data.length !== 10) throw new Error();
  const fields: unknown[] = data;
  const counts = readCompleteCounts(fields, context);
  const times = readCompleteTimes(fields);
  const presentation = readLocalPresentation(
    fields[4],
    role,
    choice.presenter,
    counts.frames,
    times.elapsedUs,
  );
  return {
    kind: "ended",
    result: {
      reason: "complete",
      ...counts,
      presentation,
      ...times,
      network: readNetwork(fields[6], counts.frames),
      engine: readEngine(fields[9]),
    },
  };
}

function readCompleteCounts(fields: unknown[], { role, choice }: ReadContext) {
  const [preset, saved, frames, bytes] = fields;
  if (
    !isChosenProfile(preset, role, choice) ||
    typeof saved !== "boolean" ||
    saved !== choice.save ||
    (role !== "laptop" && saved) ||
    !count(frames, 900) ||
    !count(bytes, frames * 1_048_576) ||
    bytes < frames
  )
    throw new Error();
  return { preset, saved, frames, bytes };
}

function isChosenProfile(preset: unknown, role: Role, choice: Choice): preset is Profile {
  return (
    typeof preset === "string" &&
    Object.hasOwn(profiles, preset) &&
    (preset === choice.preset || (role === "laptop" && choice.preset === "Saved"))
  );
}

function readCompleteTimes(fields: unknown[]) {
  const elapsedUs = fields[5];
  const retransmittedBytes = fields[7];
  const tcpRttUs = fields[8];
  if (
    (elapsedUs !== null && !count(elapsedUs, maxIntervalUs)) ||
    (retransmittedBytes !== null && !counter(retransmittedBytes, 0xffff_ffff)) ||
    (tcpRttUs !== null && !count(tcpRttUs, 0xffff_ffff))
  )
    throw new Error();
  return { elapsedUs, retransmittedBytes, tcpRttUs };
}

function readLocalPresentation(
  local: unknown,
  role: Role,
  presenter: Presenter,
  frames: number,
  elapsedUs: number | null,
): Presentation | null {
  if (role === "host") {
    if (local !== null) throw new Error();
    return null;
  }
  const presentation = readPresentation(local, presenter, frames);
  if (elapsedUs !== null && presentation.activeUs !== null && presentation.activeUs > elapsedUs)
    throw new Error();
  return presentation;
}
