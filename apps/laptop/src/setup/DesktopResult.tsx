import { Actions, Button, Heading, Measurements, Note } from "./Controls";
import { DiagnosticExport } from "./DiagnosticExport";
import { advice, type FrameRate, type Result, type History } from "./desktop";
import { FrameHistory } from "./FrameHistory";
import { FrameTimings } from "./FrameTimings";
import type { Role } from "./live";

const collectionStatus = {
  sync_timeout: "Saved locally. Report sync timed out. Use Sync saved reports on both PCs.",
  sync_denied: "Saved locally. Report sync was denied. Check app access on both PCs.",
  sync_lost: "Saved locally. The report connection closed early. Retry Sync saved reports.",
  sync_failed: "Saved locally. Report sync failed. Retry Sync saved reports or save the host ZIP.",
  saved: "Host report saved. Check paired status on the laptop.",
  paired: "Both reports saved on the laptop.",
  pending: "Saved locally. Missing reports retry after the next collected share.",
  local: "Saved locally only. The devices did not establish a shared run ID.",
  error: "Couldn’t save diagnostics. Copy the comparison report before leaving.",
};
const endings = {
  synced: [
    "Report sync complete",
    "Export the ZIP on the laptop. Check runs.csv for missing partners and host-only for unmatched attempts.",
  ],
  sync_partial: [
    "Some reports are still missing",
    "The gaming PC did not supply all matching reports. Check the original pairing and try Save host ZIP there.",
  ],
  sync_unavailable: ["Reports unavailable", "Check pairing and local storage on both PCs."],
  sync_timeout: [
    "Report sync timed out",
    "Start sync on the gaming PC first, then on the laptop within 30 seconds.",
  ],
  sync_denied: ["Report access denied", "Check private LAN access and storage permissions on both PCs."],
  sync_lost: ["Report connection interrupted", "Retry on both devices. Saved reports are retained."],
  sync_failed: [
    "Report sync failed",
    "Check pairing and matching builds. Save the host ZIP if the connection stays unavailable.",
  ],
  cancelled: ["Stopped on this device", "Check the other device before starting again."],
  viewer: ["Player disconnected", "Check that the gaming PC stopped sharing."],
  cleanup: ["Cleanup unconfirmed", "Close Stream I/O. Verify both devices have stopped before reopening."],
  unavailable: ["Desktop unavailable", "Close Stream I/O and check the installed hardware kit."],
  busy: ["Device busy", "Finish other pairing or testing steps before starting."],
  list_failed: [
    "Couldn’t find displays",
    "Check the gaming PC’s adapter, displays and installed hardware kit.",
  ],
  idle: ["No desktop result available", "Check the other device and verify that sharing has stopped."],
} as const;

export function DesktopResult({
  history,
  role,
  settings,
  result,
  fps,
  experimental,
  back,
}: {
  result: Result;
  history?: History;
  role: Role;
  settings: string;
  fps: FrameRate;
  experimental: boolean;
  back: () => void;
}) {
  return (
    <>
      {result.reason === "complete" ? (
        <CompleteSummary result={result} fps={fps} />
      ) : (
        <InterruptedSummary result={result} experimental={experimental} />
      )}
      {history?.collection && <Note>{collectionStatus[history.collection]}</Note>}
      {(history?.collection || result.reason.startsWith("sync")) && result.reason !== "cleanup" && (
        <DiagnosticExport host={role === "host"} />
      )}
      {history && <FrameHistory history={history} role={role} settings={settings} result={result} />}
      <p>Check that capture, the player and the gaming PC’s listener have stopped.</p>
      {result.reason !== "cleanup" && result.reason !== "unavailable" && (
        <Actions align="end">
          <Button onClick={back}>Back to home</Button>
        </Actions>
      )}
    </>
  );
}

function CompleteSummary({
  result,
  fps,
}: {
  result: Extract<Result, { reason: "complete" }>;
  fps: FrameRate;
}) {
  const rows: [string, string][] = [
    ["Pictures exchanged", String(result.pictures)],
    ["H.264 payload (bytes)", String(result.payloadBytes)],
    ["Longest skip between pictures", `${result.longestSkip} ${result.longestSkip === 1 ? "tick" : "ticks"}`],
    ["Skipped source ticks", String(result.skipped)],
    ["Local time including approval", `${(result.elapsedMs / 1000).toFixed(1)} s`],
  ];
  if (result.paints !== null) rows.push(["Distinct GDI paints", String(result.paints)]);
  return (
    <>
      <Heading>Desktop session complete</Heading>
      <Measurements rows={rows} />
      <FrameTimings result={result} fps={fps} />
      <Note>
        Compare counts on both devices. Skipped ticks include unused time at the end and do not prove packet
        loss. A clean finish does not confirm streaming duration, physical display timing or sustained {fps}{" "}
        fps.
      </Note>
    </>
  );
}

function InterruptedSummary({
  result,
  experimental,
}: {
  result: Exclude<Result, { reason: "complete" }>;
  experimental: boolean;
}) {
  const [title, detail] =
    result.reason === "failed" || result.reason === "timeout"
      ? [
          result.reason === "failed" ? "Desktop session interrupted" : "Desktop session timed out",
          advice[result.stage],
        ]
      : endings[result.reason];
  return (
    <>
      <Heading>{title}</Heading>
      {"encoderDetail" in result && <p className="font-semibold">{result.encoderDetail}</p>}
      <p>{detail}</p>
      {experimental && result.reason === "failed" && ["setup", "encode", "decode"].includes(result.stage) && (
        <Note>
          Check that both devices support this experimental H.264 profile. To change settings, match both
          devices and approve a new session.
        </Note>
      )}
    </>
  );
}
