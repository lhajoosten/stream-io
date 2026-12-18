import type { Role } from "./live";

const MAX_U32 = 0xffff_ffff;
const host = [1, 2, 3, 4, 11, 12, 16, 17, 18, 20];
const laptop = [5, 6, 7, 8, 9, 10, 13, 14, 15, 19, 21];
const untimed = [4, 8, 9, 18, 20, 21];

function uint(value: unknown, limit = MAX_U32): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= limit;
}

// Only fixed labels and bounded numbers reach the UI or comparison text.
function operation(code: number, tick: number, value: number, depth: number) {
  switch (code) {
    case 1:
      return value === 0 ? "Acquire new" : value === 1 ? "Acquire refresh" : null;
    case 2:
      return value === 0 && "Submit conversion and scaling";
    case 3:
      return value <= 16 && `Encode output · ${value} pending`;
    case 4:
      return value > 0 && value <= tick && `Skipped ${value} source ticks`;
    case 5:
      return value <= 15 && `GPU readback · ${value} pending`;
    case 6:
      return value === 0 && "Convert to BGRA";
    case 7:
      return value === 0 && "GDI paint";
    case 8:
      return [null, "Withheld · superseded", "Withheld · hidden", "Withheld · other"][value];
    case 9:
      return value === 0 && "Waiting screen shown";
    case 10:
      return value === 0 && "Waiting screen ended";
    case 11:
      return value > 0 && value <= depth && `Send · ${value} outstanding`;
    case 12:
      return value < depth && `ACK age · ${value} outstanding`;
    case 13:
      return value === 0 && "Receive including wait";
    case 14:
      return value === 0 && "Decoder handoff";
    case 15:
      return value === 0 && "Reply";
    case 16:
      return depth === 2 && value === 2 && "Full-window ACK wait";
    case 17:
      return value > 0 && value <= depth && `Oldest age · ${value} outstanding`;
    case 18:
      return value > 0 && `Stale or duplicate updates · ${value}`;
    case 19:
      return value === 0 && "Decode output";
    case 20:
      return value > 0 && value <= 4 && `Encoder input · ${value} pending`;
    case 21:
      return value > 0 && value <= 16 && `Decoder input · ${value} pending`;
    default:
      return null;
  }
}

function readRows(data: unknown, role: Role, budget: number, depth: number, maxima: boolean) {
  if (!Array.isArray(data) || data.length > (maxima ? 15 : 256)) return;
  const rows = [];
  let previous = 0;
  for (const raw of data) {
    if (!Array.isArray(raw) || raw.length !== 4) return;
    const [code, tick, us, value] = raw;
    if (
      !uint(code) ||
      !(role === "host" ? host : laptop).includes(code) ||
      !uint(tick, budget - 1) ||
      !uint(us) ||
      !uint(value)
    )
      return;
    const label = operation(code, tick, value, depth);
    const marker = untimed.includes(code);
    if (!label || (marker && us !== 0) || (maxima && (marker || code <= previous))) return;
    rows.push({ code, tick, label, durationUs: marker ? null : us });
    previous = code;
  }
  return rows;
}

export function readEvents(data: unknown, role: Role, budget: number, fps: number) {
  if (!Array.isArray(data) || (data.length !== 6 && data.length !== 7)) return;
  const collection: unknown = data[6];
  if (
    collection != null &&
    collection !== "saved" &&
    collection !== "paired" &&
    collection !== "pending" &&
    collection !== "sync_failed" &&
    collection !== "sync_timeout" &&
    collection !== "sync_denied" &&
    collection !== "sync_lost" &&
    collection !== "local" &&
    collection !== "error"
  )
    return;
  const [total, summary, tail, , , worst] = data;
  if (!uint(total) || !Array.isArray(summary) || summary.length !== 7) return;
  const [waits, waitedUs, superseded, hidden, other, peak, skipped] = summary;
  const depth = fps === 120 ? 2 : 1;
  if (
    !uint(waits, total) ||
    !uint(waitedUs, Number.MAX_SAFE_INTEGER) ||
    !uint(superseded, total) ||
    !uint(hidden, total) ||
    !uint(other, total) ||
    !uint(peak, depth) ||
    !uint(skipped, budget) ||
    waits + superseded + hidden + other > total ||
    (role === "host" ? waits + waitedUs + superseded + hidden + other > 0 : peak + skipped > 0)
  )
    return;
  const events = readRows(tail, role, budget, depth, false);
  const maxima = readRows(worst, role, budget, depth, true);
  if (!events || !maxima || events.length !== Math.min(total, 256) || maxima.length > total) return;
  return {
    collection,
    total,
    events,
    maxima,
    waits,
    waitedUs,
    superseded,
    hidden,
    other,
    peak,
    skipped,
  } as const;
}
