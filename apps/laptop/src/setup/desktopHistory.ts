import type { Role } from "./live";

const MAX_U32 = 0xffff_ffff;
const host = [1, 2, 3, 4, 11, 12, 16, 17, 18, 20];
const laptop = [5, 6, 7, 8, 9, 10, 13, 14, 15, 19, 21];
const untimed = [4, 8, 9, 18, 20, 21];

function uint(value: unknown, limit = MAX_U32): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= limit;
}

// Only fixed labels and bounded numbers reach the UI or comparison text.
type EventDetails = { tick: number; value: number; depth: number };
type OperationLabel = (event: EventDetails) => string | false | null | undefined;

// The code table mirrors the wire protocol while keeping each operation's
// independent bound next to its label.
const operationLabels: Record<number, OperationLabel> = {
  1: ({ value }) => (value === 0 ? "Acquire new" : value === 1 ? "Acquire refresh" : null),
  2: ({ value }) => value === 0 && "Submit conversion and scaling",
  3: ({ value }) => value <= 16 && `Encode output · ${value} pending`,
  4: ({ value, tick }) => value > 0 && value <= tick && `Skipped ${value} source ticks`,
  5: ({ value }) => value <= 15 && `GPU readback · ${value} pending`,
  6: ({ value }) => value === 0 && "Convert to BGRA",
  7: ({ value }) => value === 0 && "GDI paint",
  8: ({ value }) => [null, "Withheld · superseded", "Withheld · hidden", "Withheld · other"][value],
  9: ({ value }) => value === 0 && "Waiting screen shown",
  10: ({ value }) => value === 0 && "Waiting screen ended",
  11: ({ value, depth }) => value > 0 && value <= depth && `Send · ${value} outstanding`,
  12: ({ value, depth }) => value < depth && `ACK age · ${value} outstanding`,
  13: ({ value }) => value === 0 && "Receive including wait",
  14: ({ value }) => value === 0 && "Decoder handoff",
  15: ({ value }) => value === 0 && "Reply",
  16: ({ value, depth }) => depth === 2 && value === 2 && "Full-window ACK wait",
  17: ({ value, depth }) => value > 0 && value <= depth && `Oldest age · ${value} outstanding`,
  18: ({ value }) => value > 0 && `Stale or duplicate updates · ${value}`,
  19: ({ value }) => value === 0 && "Decode output",
  20: ({ value }) => value > 0 && value <= 4 && `Encoder input · ${value} pending`,
  21: ({ value }) => value > 0 && value <= 16 && `Decoder input · ${value} pending`,
};

function validOperationCode(code: unknown, role: Role): code is number {
  return uint(code) && (role === "host" ? host : laptop).includes(code);
}

function readRows(data: unknown, role: Role, budget: number, depth: number, maxima: boolean) {
  if (!Array.isArray(data) || data.length > (maxima ? 15 : 256)) return;
  const rows = [];
  let previous = 0;
  for (const raw of data) {
    const row = readRow(raw, role, budget, depth);
    if (!row || (maxima && (row.marker || row.code <= previous))) return;
    const { code, tick, label, marker, us } = row;
    rows.push({ code, tick, label, durationUs: marker ? null : us });
    previous = code;
  }
  return rows;
}

function readRow(raw: unknown, role: Role, budget: number, depth: number) {
  if (!Array.isArray(raw) || raw.length !== 4) return;
  const [code, tick, us, value] = raw;
  if (!validOperationCode(code, role) || !uint(tick, budget - 1) || !uint(us) || !uint(value)) return;
  const label = operationLabels[code]?.({ tick, value, depth });
  const marker = untimed.includes(code);
  if (!label || (marker && us !== 0)) return;
  return { code, tick, us, label, marker };
}

type Collection =
  | "saved"
  | "paired"
  | "pending"
  | "sync_failed"
  | "sync_timeout"
  | "sync_denied"
  | "sync_lost"
  | "local"
  | "error"
  | null
  | undefined;
const collections = [
  "saved",
  "paired",
  "pending",
  "sync_failed",
  "sync_timeout",
  "sync_denied",
  "sync_lost",
  "local",
  "error",
];
function validCollection(collection: unknown): collection is Collection {
  return collection == null || (typeof collection === "string" && collections.includes(collection));
}

export function readEvents(data: unknown, role: Role, budget: number, fps: number) {
  if (!Array.isArray(data) || (data.length !== 6 && data.length !== 7)) return;
  const collection: unknown = data[6];
  if (!validCollection(collection)) return;
  return readEventSummary(data, role, budget, fps, collection);
}

function readEventSummary(data: unknown[], role: Role, budget: number, fps: number, collection: Collection) {
  const [total, summary, tail, , , worst] = data;
  if (!uint(total) || !Array.isArray(summary) || summary.length !== 7) return;
  const [waits, waitedUs, superseded, hidden, other, peak, skipped] = summary;
  const depth = fps === 120 ? 2 : 1;
  if (!validSummary(summary, total, depth, budget, role)) return;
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

function validSummary(summary: unknown[], total: number, depth: number, budget: number, role: Role): boolean {
  const [waits, waitedUs, superseded, hidden, other, peak, skipped] = summary;
  if (
    !uint(waits, total) ||
    !uint(waitedUs, Number.MAX_SAFE_INTEGER) ||
    !uint(superseded, total) ||
    !uint(hidden, total) ||
    !uint(other, total)
  )
    return false;
  if (!uint(peak, depth) || !uint(skipped, budget) || waits + superseded + hidden + other > total)
    return false;
  return role === "host" ? waits + waitedUs + superseded + hidden + other === 0 : peak + skipped === 0;
}
