import { Note } from "./Controls";
import type { FrameRate, Result } from "./desktop";

type Complete = Extract<Result, { reason: "complete" }>;
type Timing = Complete["timings"]["exchange"];

const ms = (us: number) => `${(us / 1000).toFixed(3)} ms`;

function Stage({ label, value }: { label: string; value: Timing }) {
  return (
    <li className="py-2">
      <div className="flex flex-wrap justify-between gap-x-3">
        <strong>{label}</strong>
        <span>{value ? `${value.samples} samples` : "Unavailable"}</span>
      </div>
      {value && (
        <div className="flex flex-wrap justify-between gap-x-3">
          <span>
            p95 {ms(value.p95Us)} · p99 {ms(value.p99Us)}
          </span>
          <span>
            Max {ms(value.maxUs)} at tick {value.worstTick}
          </span>
        </div>
      )}
    </li>
  );
}

export function FrameTimings({ result, fps }: { result: Complete; fps: FrameRate }) {
  const { timings, pictures, paints, payloadBytes } = result;
  const { acquisitions, acquisitionPaints, activeUs, skipEndTick, tcpRttUs, retransmittedBytes } = timings;
  return (
    <details className="rounded-2xl border border-slate-300 px-4 text-sm leading-6 tabular-nums dark:border-slate-700">
      <summary className="cursor-pointer py-3 font-semibold text-teal-700 focus-visible:outline-2 dark:text-teal-300">
        Frame timings
      </summary>
      <div className="space-y-2 pb-3">
        <p>
          {acquisitions} captures · {pictures - acquisitions} refreshes
          {skipEndTick !== null && <> · Longest skip ended at tick {skipEndTick}</>}
        </p>
        {paints !== null && acquisitionPaints !== null && (
          <p>
            {acquisitionPaints} first capture paints · {paints - acquisitionPaints} refresh paints ·{" "}
            {pictures - paints} pictures without GDI paint
          </p>
        )}
        <p>
          {activeUs === null ? (
            "Payload rate unavailable"
          ) : (
            <>
              H.264 payload · {((payloadBytes * 8) / activeUs).toFixed(2)} Mbps over{" "}
              {(activeUs / 1_000_000).toFixed(3)} s from first send to final picture acknowledgement
            </>
          )}
        </p>
        <ul className="divide-y divide-slate-200 border-y border-slate-200 dark:divide-slate-700 dark:border-slate-700">
          <Stage label="Capture to encoded" value={timings.sourceToEncoded} />
          <Stage label="Encoded to send" value={timings.encodedToSend} />
          {paints === null && fps === 120 && (
            <>
              <Stage label="TLS write" value={timings.tlsWrite} />
              <Stage label="Full-window ACK wait" value={timings.ackWait} />
            </>
          )}
          <Stage label="Send to acknowledgement" value={timings.exchange} />
          <Stage label="Receive to reply" value={timings.handoff} />
          {paints !== null && (
            <>
              <Stage label="Receive to decode" value={timings.receiveToDecode} />
              <Stage label="Decode to GDI paint" value={timings.decodeToPaint} />
              <Stage label="Gap between GDI paints" value={timings.paintGap} />
            </>
          )}
        </ul>
        <p>
          Local TCP RTT {tcpRttUs === null ? "unavailable" : ms(tcpRttUs)} ·{" "}
          {retransmittedBytes === null
            ? "Retransmissions unavailable"
            : `${retransmittedBytes} bytes retransmitted`}
        </p>
        <Note>
          Capture timing excludes refreshes. Other stages include them. Compare zero-based ticks across
          devices. Intervals overlap, so adding them cannot measure end-to-end latency.
        </Note>
      </div>
    </details>
  );
}
