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
export type Choice = { preset: Profile; save: boolean } | { preset: "Saved"; save: false };
export type LiveAction =
  | (typeof profiles)[Profile]["start" | "save"]
  | "live_saved"
  | "live_status"
  | "live_stop"
  | "live_clear";

export function startAction(choice: Choice): LiveAction {
  if (choice.preset === "Saved") return "live_saved";
  const profile = profiles[choice.preset];
  return choice.save ? profile.save : profile.start;
}

export function requestLabel(preset: Choice["preset"]) {
  return preset === "Saved" ? "Saved · check the local prompt" : `${preset} · ${profiles[preset].rate} Mbps`;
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
export type LiveResult =
  | {
      reason: "complete";
      preset: Profile;
      saved: boolean;
      frames: number;
      bytes: number;
      paints: number | null;
      elapsedUs: number | null;
    }
  | { reason: "failed" | "timeout"; stage: Stage }
  | { reason: "cleanup" | "cancelled" | "viewer" | "launch" | "halted" };

export type LiveSession =
  | { kind: "idle" | "unknown" }
  | { kind: "active"; stopping: boolean }
  | { kind: "ended"; result: LiveResult };

function count(value: unknown, max: number): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= max;
}

// Match only the fixed tuples in setup_window/control.rs. Reject extra
// fields and never render bridge text, diagnostics or command names.
export function readLive(reply: unknown, action: LiveAction, role: Role, choice: Choice): LiveSession {
  if (!Array.isArray(reply) || reply.length !== 3) throw new Error();
  const [reason, stage, data] = reply;
  if (stage === null && data === null) {
    if (reason === "idle" && action === "live_clear") return { kind: "idle" };
    if (reason === "stopping" || (reason === "running" && action !== "live_stop")) {
      return { kind: "active", stopping: reason === "stopping" };
    }
    if (
      reason === "cleanup" ||
      reason === "cancelled" ||
      reason === "launch" ||
      reason === "halted" ||
      (reason === "viewer" && role === "laptop")
    ) {
      return { kind: "ended", result: { reason } };
    }
  }
  if (
    (reason === "failed" || reason === "timeout") &&
    data === null &&
    typeof stage === "string" &&
    Object.hasOwn(stages, stage) &&
    (stage !== "save" || (role === "laptop" && choice.save && reason === "failed")) &&
    (stage !== "decode" || role === "laptop") &&
    (stage !== "encode" || role === "host")
  ) {
    return { kind: "ended", result: { reason, stage: stage as Stage } };
  }
  if (reason === "complete" && stage === null && Array.isArray(data) && data.length === 6) {
    const [preset, saved, frames, bytes, paints, elapsedUs] = data;
    if (
      typeof preset === "string" &&
      Object.hasOwn(profiles, preset) &&
      (preset === choice.preset || (role === "laptop" && choice.preset === "Saved")) &&
      saved === choice.save &&
      (role === "laptop" || !saved) &&
      count(frames, 900) &&
      count(bytes, frames * 1_048_576) &&
      bytes >= frames &&
      (role === "laptop" ? count(paints, frames) : paints === null) &&
      (elapsedUs === null || count(elapsedUs, 120_000_000))
    ) {
      return {
        kind: "ended",
        result: { reason, preset: preset as Profile, saved, frames, bytes, paints, elapsedUs },
      };
    }
  }
  throw new Error();
}
