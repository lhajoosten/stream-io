import { readEvents } from "./desktopHistory";
import type { Role } from "./live";

export const profiles = {
  "1080p": { label: "1080p", prefix: "", fps: 60, mbps: 8 },
  "1440p": { label: "1440p", prefix: "1440_", fps: 60, mbps: 8 },
  "1440p120": { label: "2560 × 1440", prefix: "1440_120_", fps: 120, mbps: 60 },
  "1600p120": { label: "2880 × 1600", prefix: "1600_120_", fps: 120, mbps: 60 },
  "1800p120": { label: "2880 × 1800", prefix: "1800_120_", fps: 120, mbps: 60 },
} as const;
export type Profile = keyof typeof profiles;
export type FrameRate = (typeof profiles)[Profile]["fps"];
export const bitrateLabels = { default: "Profile default", "120": "120 Mbps", "240": "240 Mbps" };
export type Bitrate = keyof typeof bitrateLabels;
const bitratePrefixes = { default: "", "120": "b120_", "240": "b240_" } as const;

export function effectiveMbps(profile: Profile, bitrate: Bitrate) {
  return bitrate === "default" ? profiles[profile].mbps : Number(bitrate);
}

export type Duration = "trial" | "session";
export const durationLabels = { trial: "15 seconds", session: "Up to 65 minutes" };
export type DesktopAction =
  | "desktop_test_60"
  | "desktop_test_120"
  | `desktop_allow_${number}`
  | "desktop_sync"
  | "desktop_list"
  | "desktop_status"
  | "desktop_stop"
  | `desktop_${"" | "collect_"}${(typeof bitratePrefixes)[Bitrate]}${(typeof profiles)[Profile]["prefix"]}${Duration}_${number}`;

export type Display = { number: number; width: number; height: number };
export const displayName = ({ number, width, height }: Display) => `Display ${number} · ${width} × ${height}`;

export type Source = { display: Display; index: number };

export function supports1440(role: Role, source?: Source) {
  return role === "laptop" || (source?.display.width === 2560 && source.display.height === 1440);
}

// A display change never silently downgrades an experimental request.
// Keep the original inventory ordinal, even in a mixed-resolution list.
export function desktopStart(
  role: Role,
  source: Source | undefined,
  profile: Profile,
  duration: Duration,
  bitrate: Bitrate = "default",
  collect = false,
): DesktopAction | undefined {
  if (profile !== "1080p" && !supports1440(role, source)) return;
  const index = role === "host" ? source?.index : 0;
  if (!counter(index, 15)) return;
  return `desktop_${collect ? "collect_" : ""}${bitratePrefixes[bitrate]}${profiles[profile].prefix}${duration}_${index}`;
}

export const advice = {
  approval: "Check pairing and local permission on both devices. A prompt may have expired or been declined.",
  setup: "Check the installed hardware kit and selected adapter on this device.",
  connection:
    "Check that both devices run the same updated build and still use the paired addresses on your private network. Ask the network owner to check the gaming PC’s scoped discovery and streaming rules. For a new attempt, choose the same resolution, frame rate, bitrate and duration on both devices. Start on the gaming PC first.",
  host_discovery_port_in_use:
    "Windows could not open any of the gaming PC’s desktop discovery ports. Close any other Stream I/O pairing or sharing sessions on the gaming PC, then try again.",
  encode: "Check the gaming PC’s adapter and display. Keep the approved display connected and visible.",
  transfer: "Check the private network and both devices. An interruption alone cannot identify its cause.",
  decode: "Check the laptop’s adapter and decoder. Keep the player visible.",
  completion: "The devices could not confirm a clean finish here. Compare results on both devices.",
};

const encoderFailures: Record<string, string> = {
  exit_error: "Encoder exited with an error (1).",
  exit_usage: "Encoder rejected its arguments (2).",
  exit_unsupported: "Encoder reported an unsupported operation (3).",
  exit_mismatch: "Encoder reported a mismatch (4).",
  exit_other: "Encoder exited unexpectedly.",
  interrupted: "No encoder failure or timeout was confirmed.",
};
const encoderTimeouts: Record<string, string> = {
  inactivity: "The host saw no progress before the inactivity limit.",
  total: "The host reached the time limit for this phase.",
  socket: "The host socket timed out.",
};

export type Result =
  | {
      reason:
        | "synced"
        | "sync_partial"
        | "sync_unavailable"
        | "sync_timeout"
        | "sync_denied"
        | "sync_lost"
        | "sync_failed"
        | "cancelled"
        | "viewer"
        | "cleanup"
        | "unavailable"
        | "busy"
        | "list_failed"
        | "idle";
    }
  | { reason: "failed" | "timeout"; stage: keyof typeof advice; encoderDetail?: string }
  | {
      reason: "complete";
      pictures: number;
      skipped: number;
      paints: number | null;
      elapsedMs: number;
      payloadBytes: number;
      longestSkip: number;
      timings: ReturnType<typeof readTimings>;
    };

export type DesktopSession =
  | { kind: "idle" | "unknown" }
  | { kind: "listed"; displays: Display[] }
  | { kind: "active"; stopping: boolean }
  | { kind: "ended"; result: Result; history?: History };

export type History = NonNullable<ReturnType<typeof readHistory>>;

function counter(n: unknown, max: number): n is number {
  return typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= max;
}

// Each stage can lack observations. A measured zero duration is still valid.
function parseStage(value: unknown, coverage: number, budget: number) {
  if (value === null) return null;
  if (!Array.isArray(value) || value.length !== 5) return;
  const [samples, p95Us, p99Us, maxUs, worstTick] = value;
  if (
    !counter(samples, coverage) ||
    samples === 0 ||
    !counter(maxUs, Number.MAX_SAFE_INTEGER) ||
    !counter(p99Us, maxUs) ||
    !counter(p95Us, p99Us) ||
    !counter(worstTick, budget - 1)
  )
    return;
  return { samples, p95Us, p99Us, maxUs, worstTick };
}

function readStage(value: unknown, coverage: number, budget: number) {
  const stage = parseStage(value, coverage, budget);
  if (stage === undefined) throw new Error();
  return stage;
}

function optionalCounter(value: unknown, max: number) {
  if (value === null || counter(value, max)) return value;
  throw new Error();
}

function readTimings(
  value: unknown,
  pictures: number,
  paints: number | null,
  longestSkip: number,
  seconds: number,
  fps: FrameRate,
) {
  if (!Array.isArray(value) || value.length !== 12) throw new Error();
  const [capture, active, encoded, send, exchange, decoded, painted, gap, wait, write, rtt, retransmits] =
    value;
  if (!Array.isArray(capture) || capture.length !== 4) throw new Error();
  const [count, firstPaints, handoff, endTick] = capture;
  if (!counter(count, pictures) || !count) throw new Error();
  const acquisitionPaints = optionalCounter(firstPaints, Math.min(count, paints ?? 0));
  const refreshes = pictures - count;
  if (
    paints === null
      ? acquisitionPaints !== null
      : acquisitionPaints === null || paints - acquisitionPaints > refreshes
  )
    throw new Error();
  const activeUs = optionalCounter(active, Number.MAX_SAFE_INTEGER);
  if (activeUs === 0) throw new Error();

  const budget = seconds * fps;
  const skipEndTick = optionalCounter(endTick, budget - 1);
  if (longestSkip === 0 ? skipEndTick !== null : skipEndTick === null || skipEndTick <= longestSkip)
    throw new Error();
  const pipelined = paints === null && fps === 120;
  return {
    acquisitions: count,
    skipEndTick,
    acquisitionPaints,
    activeUs,
    sourceToEncoded: readStage(encoded, count, budget),
    encodedToSend: readStage(send, pictures, budget),
    exchange: readStage(exchange, pictures, budget),
    handoff: readStage(handoff, pictures, budget),
    receiveToDecode: readStage(decoded, paints === null ? 0 : pictures, budget),
    decodeToPaint: readStage(painted, paints ?? 0, budget),
    paintGap: readStage(gap, (paints ?? 1) - 1, budget),
    ackWait: readStage(wait, pipelined ? pictures : 0, budget),
    tlsWrite: readStage(write, pipelined ? pictures : 0, budget),
    tcpRttUs: optionalCounter(rtt, 0xffff_ffff),
    retransmittedBytes: optionalCounter(retransmits, 0xffff_ffff),
  };
}

function readDisplays(data: unknown): Display[] {
  if (!Array.isArray(data) || data.length > 16) throw new Error();
  const seen = new Set<number>();
  const displays: Display[] = [];
  for (const item of data) {
    if (!Array.isArray(item) || item.length !== 3) throw new Error();
    const [number, width, height] = item;
    if (!counter(number, 99999) || !number || seen.has(number)) throw new Error();
    if (!(width === 1920 && height === 1080) && !(width === 2560 && height === 1440)) throw new Error();
    seen.add(number);
    displays.push({ number, width, height });
  }
  return displays;
}

// Accept only the fixed tuples for the operation we requested. Never
// display raw bridge data or pass native device identifiers back to Rust.
export function readDesktop(
  reply: unknown,
  action: DesktopAction,
  role: Role,
  duration: Duration,
  listing: boolean,
  profile: Profile,
): DesktopSession {
  if (!Array.isArray(reply) || (reply.length !== 2 && reply.length !== 3)) throw new Error();
  const outcome = readOutcome(reply, action, role, duration, listing, profile);
  if (reply.length === 2 || reply[2] === null) return outcome;
  if (listing || outcome.kind !== "ended" || ["busy", "list_failed", "idle"].includes(outcome.result.reason))
    throw new Error();
  // Diagnostics are optional. Never lose a primary outcome to a malformed history.
  const history = readHistory(reply[2], outcome.result, role, duration, profile);
  return history ? { ...outcome, history } : outcome;
}

function readHistory(data: unknown, result: Result, role: Role, duration: Duration, profile: Profile) {
  const fps = profiles[profile].fps;
  const budget = (duration === "trial" ? 15 : 3900) * fps;
  const rows = readEvents(data, role, budget, fps);
  if (!rows || !Array.isArray(data)) return;
  const firstPaints = result.reason === "complete" ? (result.timings.acquisitionPaints ?? 0) : 0;
  const captureGap = parseStage(data[3], Math.max(0, firstPaints - 1), budget);
  const spanUs: unknown = data[4];
  if (
    captureGap === undefined ||
    (spanUs !== null && (!counter(spanUs, Number.MAX_SAFE_INTEGER) || !spanUs || firstPaints < 2))
  )
    return;
  const cadence =
    captureGap && captureGap.samples === firstPaints - 1 && spanUs
      ? (captureGap.samples * 1_000_000) / spanUs
      : null;
  return { ...rows, captureGap, spanUs, cadence };
}

function readOutcome(
  reply: unknown[],
  action: DesktopAction,
  role: Role,
  duration: Duration,
  listing: boolean,
  profile: Profile,
): DesktopSession {
  const [reason, data] = reply;
  if (listing && role !== "host") throw new Error();
  if (data === null) {
    if (
      reason === "stopping" ||
      (reason === (listing ? "listing" : "running") && action !== "desktop_stop")
    ) {
      return { kind: "active", stopping: reason === "stopping" };
    }
    if (
      reason === "unavailable" ||
      reason === "cleanup" ||
      reason === "busy" ||
      reason === "cancelled" ||
      reason === "synced" ||
      reason === "sync_partial" ||
      reason === "sync_unavailable" ||
      reason === "sync_timeout" ||
      reason === "sync_denied" ||
      reason === "sync_lost" ||
      reason === "sync_failed" ||
      (reason === "idle" && action === "desktop_status") ||
      (reason === "viewer" && role === "laptop") ||
      (reason === "list_failed" && listing)
    ) {
      return { kind: "ended", result: { reason } };
    }
  }
  if (
    (reason === "failed" || reason === "timeout") &&
    role === "host" &&
    !listing &&
    Array.isArray(data) &&
    data.length === 3
  ) {
    const [stage, streaming, code] = data;
    const details = reason === "failed" ? encoderFailures : encoderTimeouts;
    if (
      stage !== "encode" ||
      typeof streaming !== "boolean" ||
      typeof code !== "string" ||
      !Object.hasOwn(details, code)
    )
      throw new Error();
    const phase = streaming ? "During streaming" : "Before streaming";
    return { kind: "ended", result: { reason, stage, encoderDetail: `${phase} · ${details[code]}` } };
  }
  if (
    (reason === "failed" || reason === "timeout") &&
    typeof data === "string" &&
    Object.hasOwn(advice, data) &&
    (data !== "encode" || role === "host") &&
    (data !== "decode" || role === "laptop") &&
    (data !== "host_discovery_port_in_use" || (reason === "failed" && role === "host" && !listing))
  ) {
    return { kind: "ended", result: { reason, stage: data as keyof typeof advice } };
  }
  if (reason === "listed" && listing && action !== "desktop_stop") {
    return { kind: "listed", displays: readDisplays(data) };
  }
  if (reason === "complete" && !listing && Array.isArray(data) && data.length === 8) {
    const [seconds, pictures, skipped, paints, elapsedMs, payloadBytes, longestSkip, timings] = data;
    if (
      seconds === (duration === "trial" ? 15 : 3900) &&
      counter(pictures, seconds * profiles[profile].fps) &&
      pictures > 0 &&
      skipped === seconds * profiles[profile].fps - pictures &&
      (role === "host" ? paints === null : counter(paints, pictures) && paints > 0) &&
      counter(elapsedMs, Number.MAX_SAFE_INTEGER) &&
      // Each coded picture has a nonempty payload of at most 1 MiB.
      counter(payloadBytes, pictures * 1_048_576) &&
      payloadBytes >= pictures &&
      counter(longestSkip, pictures === 1 ? 0 : skipped)
    ) {
      return {
        kind: "ended",
        result: {
          reason,
          pictures,
          skipped,
          paints,
          elapsedMs,
          payloadBytes,
          longestSkip,
          timings: readTimings(timings, pictures, paints, longestSkip, seconds, profiles[profile].fps),
        },
      };
    }
  }
  throw new Error();
}
