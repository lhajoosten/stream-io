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

export const durationSeconds = { "1m": 60, "5m": 300, "15m": 900, "60m": 3600 } as const;
export type Duration = keyof typeof durationSeconds;
export const durationLabels: Record<Duration, string> = {
  "1m": "1 minute",
  "5m": "5 minutes",
  "15m": "15 minutes",
  "60m": "60 minutes",
};
type ReadDuration = Duration | "trial" | "session";
const secondsFor = (duration: ReadDuration) =>
  duration === "trial" ? 15 : duration === "session" ? 3900 : durationSeconds[duration];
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
type StartOptions = {
  role: Role;
  source: Source | undefined;
  profile: Profile;
  duration: Duration;
  bitrate?: Bitrate;
  collect?: boolean;
};

export function desktopStart({
  role,
  source,
  profile,
  duration,
  bitrate = "default",
  collect = false,
}: StartOptions): DesktopAction | undefined {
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

type TimingContext = {
  pictures: number;
  paints: number | null;
  longestSkip: number;
  seconds: number;
  fps: FrameRate;
};

function readTimings(value: unknown, { pictures, paints, longestSkip, seconds, fps }: TimingContext) {
  if (!Array.isArray(value) || value.length !== 12) throw new Error();
  const [capture, active, encoded, send, exchange, decoded, painted, gap, wait, write, rtt, retransmits] =
    value;
  const { count, acquisitionPaints, handoff, endTick } = readCaptureTiming(capture, pictures, paints);
  const activeUs = optionalCounter(active, Number.MAX_SAFE_INTEGER);
  if (activeUs === 0) throw new Error();

  const budget = seconds * fps;
  const skipEndTick = readSkipEndTick(endTick, budget, longestSkip);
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

function readSkipEndTick(value: unknown, budget: number, longestSkip: number) {
  const endTick = optionalCounter(value, budget - 1);
  if (longestSkip === 0 ? endTick !== null : endTick === null || endTick <= longestSkip) throw new Error();
  return endTick;
}

function readCaptureTiming(capture: unknown, pictures: number, paints: number | null) {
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
  return { count, acquisitionPaints, handoff, endTick };
}

function readDisplays(data: unknown): Display[] {
  if (!Array.isArray(data) || data.length > 16) throw new Error();
  const seen = new Set<number>();
  const displays: Display[] = [];
  for (const item of data) {
    const display = readDisplay(item, seen);
    const { number } = display;
    seen.add(number);
    displays.push(display);
  }
  return displays;
}

function readDisplay(item: unknown, seen: Set<number>): Display {
  if (!Array.isArray(item) || item.length !== 3) throw new Error();
  const [number, width, height] = item;
  if (!counter(number, 99999) || !number || seen.has(number)) throw new Error();
  if (!(width === 1920 && height === 1080) && !(width === 2560 && height === 1440)) throw new Error();
  return { number, width, height };
}

// Accept only the fixed tuples for the operation we requested. Never
// display raw bridge data or pass native device identifiers back to Rust.
type DesktopRequest = {
  action: DesktopAction;
  role: Role;
  duration: ReadDuration;
  listing: boolean;
  profile: Profile;
};

export function readDesktop(reply: unknown, request: DesktopRequest): DesktopSession {
  const { role, duration, listing, profile } = request;
  if (!Array.isArray(reply) || (reply.length !== 2 && reply.length !== 3)) throw new Error();
  const outcome = readOutcome(reply, request);
  if (reply.length === 2 || reply[2] === null) return outcome;
  if (listing || outcome.kind !== "ended" || ["busy", "list_failed", "idle"].includes(outcome.result.reason))
    throw new Error();
  // Diagnostics are optional. Never lose a primary outcome to a malformed history.
  const history = readHistory(reply[2], outcome.result, role, duration, profile);
  return history ? { ...outcome, history } : outcome;
}

function readHistory(data: unknown, result: Result, role: Role, duration: ReadDuration, profile: Profile) {
  const fps = profiles[profile].fps;
  const budget = secondsFor(duration) * fps;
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
  const cadence = captureCadence(captureGap, firstPaints, spanUs);
  return { ...rows, captureGap, spanUs, cadence };
}

function captureCadence(
  captureGap: ReturnType<typeof parseStage>,
  firstPaints: number,
  spanUs: number | null,
) {
  return captureGap && captureGap.samples === firstPaints - 1 && spanUs
    ? (captureGap.samples * 1_000_000) / spanUs
    : null;
}

function readOutcome(reply: unknown[], request: DesktopRequest): DesktopSession {
  const { action, role, listing } = request;
  const [reason, data] = reply;
  if (listing && role !== "host") throw new Error();
  if (data === null) return readSimpleOutcome(reason, request);
  if (reason === "failed" || reason === "timeout") return readFailure(reason, data, request);
  if (reason === "listed" && listing && action !== "desktop_stop") {
    return { kind: "listed", displays: readDisplays(data) };
  }
  if (reason === "complete" && !listing) return readComplete(data, request);
  throw new Error();
}

function readSimpleOutcome(reason: unknown, { action, role, listing }: DesktopRequest): DesktopSession {
  if (reason === "stopping" || (reason === (listing ? "listing" : "running") && action !== "desktop_stop")) {
    return { kind: "active", stopping: reason === "stopping" };
  }
  if (reason === "idle" && action === "desktop_status") return { kind: "ended", result: { reason } };
  if (reason === "viewer" && role === "laptop") return { kind: "ended", result: { reason } };
  if (reason === "list_failed" && listing) return { kind: "ended", result: { reason } };
  return readTerminalOutcome(reason);
}

function readTerminalOutcome(reason: unknown): DesktopSession {
  switch (reason) {
    case "unavailable":
    case "cleanup":
    case "busy":
    case "cancelled":
    case "synced":
    case "sync_partial":
    case "sync_unavailable":
    case "sync_timeout":
    case "sync_denied":
    case "sync_lost":
    case "sync_failed":
      return { kind: "ended", result: { reason } };
    default:
      throw new Error();
  }
}

function readFailure(reason: "failed" | "timeout", data: unknown, request: DesktopRequest): DesktopSession {
  const { role, listing } = request;
  if (role === "host" && !listing && Array.isArray(data) && data.length === 3) {
    return readEncoderFailure(reason, data);
  }
  if (typeof data === "string" && Object.hasOwn(advice, data) && validFailureStage(data, reason, request)) {
    return { kind: "ended", result: { reason, stage: data as keyof typeof advice } };
  }
  throw new Error();
}

function validFailureStage(
  stage: string,
  reason: "failed" | "timeout",
  { role, listing }: DesktopRequest,
): boolean {
  if (stage === "encode" && role !== "host") return false;
  if (stage === "decode" && role !== "laptop") return false;
  return stage !== "host_discovery_port_in_use" || (reason === "failed" && role === "host" && !listing);
}

function readEncoderFailure(reason: "failed" | "timeout", data: unknown[]): DesktopSession {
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

function readComplete(data: unknown, { role, duration, profile }: DesktopRequest): DesktopSession {
  if (!Array.isArray(data) || data.length !== 8) throw new Error();
  const fields: unknown[] = data;
  const [seconds, pictures, skipped, paints, elapsedMs, payloadBytes, longestSkip, timings] = fields;
  const fps = profiles[profile].fps;
  const expectedSeconds = secondsFor(duration);
  if (
    seconds !== expectedSeconds ||
    typeof skipped !== "number" ||
    !validFrameCounts(pictures, skipped, expectedSeconds * fps) ||
    !validPaints(paints, pictures, role)
  )
    throw new Error();
  // Each coded picture has a nonempty payload of at most 1 MiB.
  if (
    !counter(elapsedMs, Number.MAX_SAFE_INTEGER) ||
    !validPayload(payloadBytes, pictures) ||
    !counter(longestSkip, pictures === 1 ? 0 : skipped)
  )
    throw new Error();
  return {
    kind: "ended",
    result: {
      reason: "complete",
      pictures,
      skipped,
      paints,
      elapsedMs,
      payloadBytes,
      longestSkip,
      timings: readTimings(timings, { pictures, paints, longestSkip, seconds: expectedSeconds, fps }),
    },
  };
}

function validFrameCounts(pictures: unknown, skipped: unknown, budget: number): pictures is number {
  return counter(pictures, budget) && pictures > 0 && skipped === budget - pictures;
}

function validPayload(payloadBytes: unknown, pictures: number): payloadBytes is number {
  return counter(payloadBytes, pictures * 1_048_576) && payloadBytes >= pictures;
}

function validPaints(paints: unknown, pictures: number, role: Role): paints is number | null {
  return role === "host" ? paints === null : counter(paints, pictures) && paints > 0;
}
