import { TestSeries } from "./TestSeries";
import { DiagnosticExport } from "./DiagnosticExport";
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useDesktopSession } from "./useDesktopSession";
import { Actions, Button, Heading, Measurements, Note, Screen } from "./Controls";
import { advice, displayName, durationLabels, type FrameRate, type Result, type History } from "./desktop";
import { DesktopHero } from "./DesktopHero";
import { FrameHistory } from "./FrameHistory";
import { FrameTimings } from "./FrameTimings";
import { SetupIcon } from "./SetupIcon";
import { DisplayPicker, StreamOptions } from "./StreamOptions";
import type { Role } from "./live";

type Props = {
  collect: boolean;
  setCollect: (enabled: boolean) => void;
  role: Role;
  adapter: number;
  changing: boolean;
  controls: ReactNode;
  motion: () => void;
  back: () => void;
};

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

function DesktopResult({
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

export function Desktop(props: Props) {
  const { role, collect, changing, back } = props;
  const [series, setSeries] = useState(false);
  const state = useDesktopSession(role, collect, changing);
  const { status } = state;
  const main = useRef<HTMLElement>(null);
  const displayMenu = useRef<HTMLSelectElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    window.scrollTo(0, 0);
    (displayMenu.current ?? (status.stopping ? null : stop.current) ?? main.current)?.focus();
  }, [status.session.kind, status.stopping]);

  if (series) return <TestSeries role={role} back={back} />;
  if (status.session.kind === "idle" || status.session.kind === "listed") {
    return (
      <ReadyDesktop
        setup={{
          role,
          collect,
          setCollect: props.setCollect,
          changing,
          controls: props.controls,
          motion: props.motion,
        }}
        stream={{
          display: state.display,
          options: state.options,
          summary: state.summary,
          commands: state.commands,
        }}
        main={main}
        displayMenu={displayMenu}
        setSeries={setSeries}
      />
    );
  }
  return (
    <ActiveDesktop
      role={role}
      adapter={props.adapter}
      back={back}
      status={status}
      summary={state.summary}
      duration={state.options.duration}
      source={state.display.source}
      main={main}
      stop={stop}
    />
  );
}

type DesktopState = ReturnType<typeof useDesktopSession>;
type ReadyDesktopProps = {
  setup: Pick<Props, "role" | "collect" | "setCollect" | "changing" | "controls" | "motion">;
  stream: Pick<DesktopState, "display" | "options" | "summary" | "commands">;
  main: RefObject<HTMLElement | null>;
  displayMenu: RefObject<HTMLSelectElement | null>;
  setSeries: (value: boolean) => void;
};

function ReadyDesktop({ setup, stream, main, displayMenu, setSeries }: ReadyDesktopProps) {
  const { role, collect, setCollect, changing, controls, motion } = setup;
  const { display, options, summary, commands } = stream;
  const host = role === "host";
  return (
    <Screen ref={main} compact="desktop" centered>
      <DesktopHero host={host} fps={summary.fps} mbps={summary.mbps} />
      <div className="rounded-2xl border border-slate-200 bg-white shadow-sm dark:border-slate-700 dark:bg-slate-900">
        {controls}
        <fieldset
          className="min-w-0 space-y-[calc(0.5rem+var(--desktop-spacing))] px-4 py-[calc(0.25rem+var(--desktop-spacing))] sm:px-5"
          disabled={changing}
        >
          {host && <DisplayPicker ref={displayMenu} {...display} />}
          <StreamOptions {...options} />
          <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={collect}
                onChange={(event) => setCollect(event.target.checked)}
              />
              Collect diagnostics
            </label>
            {collect && (
              <Button variant="secondary" onClick={commands.syncReports}>
                Sync saved reports
              </Button>
            )}
            {host && collect && <DiagnosticExport host />}
            {!host && <DiagnosticExport />}
          </div>
          {collect && (
            <p className="text-sm">
              Enable on both PCs. Save the last 20 runs locally and sync numeric reports to the paired laptop
              after each share. Sync saved reports also sends unmatched host attempts. Start on the gaming PC
              first. No screen content.
            </p>
          )}
        </fieldset>
      </div>
      <div className="flex items-start gap-2 text-sm leading-5">
        <SetupIcon name="lock" />
        <p id="desktop-permission">
          {host ? (
            <>
              <strong>Your entire display will be visible, including notifications.</strong> Hide private
              content. Approve here, then on the laptop within 60 seconds. Confirm the display on this PC.
            </>
          ) : (
            <>
              <strong>Start on the gaming PC first.</strong> Approve here within 60 seconds of PC approval.
              The PC owner must confirm the display before you can view it. Keep this screen private.
            </>
          )}{" "}
          Stay present throughout.
        </p>
      </div>
      <Actions align="end">
        <Button variant="secondary" disabled={changing} aria-describedby="pattern" onClick={motion}>
          <span className="flex items-center justify-center gap-2">
            <SetupIcon name="motion" />
            Motion test
          </span>
        </Button>
        <span id="pattern" className="sr-only">
          Generated pattern only
        </span>
        <Button variant="secondary" disabled={changing} onClick={() => setSeries(true)}>
          Test series
        </Button>
        <Button
          disabled={!commands.canStart}
          aria-describedby="desktop-permission"
          onClick={(event) => commands.begin(event.detail)}
        >
          <span className="flex items-center justify-center gap-3">
            {host ? "Share desktop" : "Watch desktop"}
            <SetupIcon name="forward" />
          </span>
        </Button>
      </Actions>
    </Screen>
  );
}

type ActiveDesktopProps = Pick<Props, "role" | "adapter" | "back"> &
  Pick<DesktopState, "status" | "summary"> & {
    duration: DesktopState["options"]["duration"];
    source: DesktopState["display"]["source"];
    main: RefObject<HTMLElement | null>;
    stop: RefObject<HTMLButtonElement | null>;
  };

function ActiveDesktop({
  role,
  adapter,
  back,
  status,
  summary,
  duration,
  source,
  main,
  stop,
}: ActiveDesktopProps) {
  return (
    <Screen ref={main} centered>
      <p className="font-semibold text-teal-700 dark:text-teal-300">
        {status.syncing ? "Report recovery" : `Adapter ${adapter}`}
        {source && ` · ${displayName(source.display)}`}
        {!status.syncing &&
          !status.listing &&
          ` · ${durationLabels[duration]} · ${summary.label} stream${summary.experimental ? " (experimental)" : ""} · ${summary.fps} fps target · ${summary.mbps} Mbps target`}
      </p>
      {status.session.kind === "ended" ? (
        <DesktopResult
          history={status.session.history}
          role={role}
          settings={`${summary.label} · ${summary.fps} fps · ${summary.mbps} Mbps target · ${durationLabels[duration]}`}
          result={status.session.result}
          fps={summary.fps}
          experimental={summary.experimental}
          back={back}
        />
      ) : (
        <DesktopProgress role={role} status={status} stop={stop} />
      )}
    </Screen>
  );
}

type ProgressProps = {
  role: Role;
  status: DesktopState["status"];
  stop: RefObject<HTMLButtonElement | null>;
};

function DesktopProgress({ role, status, stop }: ProgressProps) {
  const unknown = status.session.kind === "unknown";
  return (
    <>
      <div role={unknown ? "alert" : "status"}>
        <Heading>{progressHeading(status)}</Heading>
      </div>
      <Actions align="end">
        {unknown && (
          <Button variant="secondary" onClick={status.checkStatus}>
            Check status
          </Button>
        )}
        <Button ref={stop} disabled={status.stopping} onClick={status.stop}>
          {status.stopping ? "Stopping…" : "Stop"}
        </Button>
      </Actions>
      <ProgressDescription role={role} status={status} />
      <Note>Closing this window also requests Stop.</Note>
    </>
  );
}

function progressHeading(status: DesktopState["status"]) {
  if (status.session.kind === "unknown") return "Desktop status unavailable";
  if (status.stopping) return "Stopping";
  if (status.syncing) return "Syncing saved reports";
  return status.listing ? "Finding displays" : "Desktop session in progress";
}

function ProgressDescription({ role, status }: Pick<ProgressProps, "role" | "status">) {
  const host = role === "host";
  if (status.session.kind === "unknown" || status.stopping)
    return (
      <p>
        Decline open prompts. Check both devices and verify that capture, the player and the listener have
        stopped.
      </p>
    );
  if (status.syncing)
    return (
      <p>
        {host
          ? "Select Sync saved reports on the laptop within 30 seconds."
          : "Start sync on the gaming PC first."}{" "}
        Screen sharing stays off.
      </p>
    );
  if (status.listing) return <p>Checking display information only. Capture stays off.</p>;
  return (
    <>
      <p>
        Check the separate Windows prompt. Verify the paired device, program, resolution, frame rate, bitrate
        and duration before approving.
        {host
          ? " Start on the laptop within 60 seconds of approval here. Then confirm the exact display in the capture window within 30 seconds."
          : " The app finds the paired gaming PC after you approve. Wait for the PC owner to confirm the display. Video opens in a separate player."}
      </p>
      <p>
        Stay present. Stop if private content may appear.{" "}
        {host ? "Keep the Stop sharing control visible." : "You can also disconnect in the player."}
      </p>
    </>
  );
}
