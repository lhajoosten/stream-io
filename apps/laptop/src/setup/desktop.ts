import type { Role } from "./live";

export type Resolution = "1080p" | "1440p";
export type Duration = "trial" | "session";
export const durationLabels = { trial: "15 seconds", session: "Up to 65 minutes" };
export type DesktopAction =
  | "desktop_list"
  | "desktop_status"
  | "desktop_stop"
  | `desktop_${"" | "1440_"}${Duration}_${number}`;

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
  resolution: Resolution,
  duration: Duration,
): DesktopAction | undefined {
  if (resolution === "1440p" && !supports1440(role, source)) return;
  const index = role === "host" ? source?.index : 0;
  if (!counter(index, 15)) return;
  return resolution === "1440p" ? `desktop_1440_${duration}_${index}` : `desktop_${duration}_${index}`;
}

export const advice = {
  approval: "Check pairing and local permission on both devices. A prompt may have expired or been declined.",
  setup: "Check the installed hardware kit and selected adapter on this device.",
  connection:
    "Check pairing and your private network. For a new attempt, choose the same resolution and duration on both devices. Start on the gaming PC first.",
  encode: "Check the gaming PC’s adapter and display. Keep the approved display connected and visible.",
  transfer: "Check the private network and both devices. An interruption alone cannot identify its cause.",
  decode: "Check the laptop’s adapter and decoder. Keep the player visible.",
  completion: "The devices could not confirm a clean finish here. Compare results on both devices.",
};

export type Result =
  | { reason: "cancelled" | "viewer" | "cleanup" | "unavailable" | "busy" | "list_failed" | "idle" }
  | { reason: "failed" | "timeout"; stage: keyof typeof advice }
  | { reason: "complete"; pictures: number; skipped: number; paints: number | null; elapsedMs: number };

export type DesktopSession =
  | { kind: "idle" | "unknown" }
  | { kind: "listed"; displays: Display[] }
  | { kind: "active"; stopping: boolean }
  | { kind: "ended"; result: Result };

function counter(n: unknown, max: number): n is number {
  return typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= max;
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
): DesktopSession {
  if (!Array.isArray(reply) || reply.length !== 2) throw new Error();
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
      (reason === "idle" && action === "desktop_status") ||
      (reason === "viewer" && role === "laptop") ||
      (reason === "list_failed" && listing)
    ) {
      return { kind: "ended", result: { reason } };
    }
  }
  if (
    (reason === "failed" || reason === "timeout") &&
    typeof data === "string" &&
    Object.hasOwn(advice, data) &&
    (data !== "encode" || role === "host") &&
    (data !== "decode" || role === "laptop")
  ) {
    return { kind: "ended", result: { reason, stage: data as keyof typeof advice } };
  }
  if (reason === "listed" && listing && action !== "desktop_stop") {
    return { kind: "listed", displays: readDisplays(data) };
  }
  if (reason === "complete" && !listing && Array.isArray(data) && data.length === 5) {
    const [seconds, pictures, skipped, paints, elapsedMs] = data;
    if (
      seconds === (duration === "trial" ? 15 : 3900) &&
      counter(pictures, seconds * 60) &&
      pictures > 0 &&
      skipped === seconds * 60 - pictures &&
      (role === "host" ? paints === null : counter(paints, pictures)) &&
      counter(elapsedMs, Number.MAX_SAFE_INTEGER)
    ) {
      return { kind: "ended", result: { reason, pictures, skipped, paints, elapsedMs } };
    }
  }
  throw new Error();
}
