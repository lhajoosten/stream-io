import { TestSeries } from "./TestSeries";
import { DiagnosticExport } from "./DiagnosticExport";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useSetup } from "./bridge";
import { Actions, Button, Heading, Measurements, Note, Screen } from "./Controls";
import {
  advice,
  desktopStart,
  supports1440,
  displayName,
  durationLabels,
  readDesktop,
  type DesktopAction,
  type DesktopSession,
  type Source,
  profiles,
  effectiveMbps,
  type Bitrate,
  type Profile,
  type FrameRate,
  type Duration,
  type Result,
  type History,
} from "./desktop";
import { DesktopHero } from "./DesktopHero";
import { FrameHistory } from "./FrameHistory";
import { FrameTimings } from "./FrameTimings";
import { SetupIcon } from "./SetupIcon";
import { DisplayPicker, StreamOptions } from "./StreamOptions";
import type { Role } from "./live";

const idle = { kind: "idle" } as const;
const lost = { kind: "unknown" } as const;
const active = { kind: "active", stopping: false } as const;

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
  let summary;
  if (result.reason === "complete") {
    const rows: [string, string][] = [
      ["Pictures exchanged", String(result.pictures)],
      ["H.264 payload (bytes)", String(result.payloadBytes)],
      [
        "Longest skip between pictures",
        `${result.longestSkip} ${result.longestSkip === 1 ? "tick" : "ticks"}`,
      ],
      ["Skipped source ticks", String(result.skipped)],
      ["Local time including approval", `${(result.elapsedMs / 1000).toFixed(1)} s`],
    ];
    if (result.paints !== null) rows.push(["Distinct GDI paints", String(result.paints)]);
    summary = (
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
  } else {
    const [title, detail] =
      result.reason === "failed" || result.reason === "timeout"
        ? [
            result.reason === "failed" ? "Desktop session interrupted" : "Desktop session timed out",
            advice[result.stage],
          ]
        : endings[result.reason];
    summary = (
      <>
        <Heading>{title}</Heading>
        {"encoderDetail" in result && <p className="font-semibold">{result.encoderDetail}</p>}
        <p>{detail}</p>
        {experimental &&
          result.reason === "failed" &&
          ["setup", "encode", "decode"].includes(result.stage) && (
            <Note>
              Check that both devices support this experimental H.264 profile. To change settings, match both
              devices and approve a new session.
            </Note>
          )}
      </>
    );
  }
  return (
    <>
      {summary}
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

export function Desktop({ collect, setCollect, role, adapter, changing, controls, motion, back }: Props) {
  const host = role === "host";
  const [series, setSeries] = useState(false);
  const [duration, setDuration] = useState<Duration>("trial");
  const [source, setSource] = useState<Source>();
  const [syncing, setSyncing] = useState(false);
  const [profile, setProfile] = useState<Profile>("1080p");
  const [bitrate, setBitrate] = useState<Bitrate>("default");
  const { label, fps } = profiles[profile];
  const mbps = effectiveMbps(profile, bitrate);
  const experimental = profile !== "1080p" || bitrate !== "default";
  const start = desktopStart(role, source, profile, duration, bitrate, collect);
  const listing = host && !source && !syncing;
  const read = useCallback(
    (reply: unknown, action: DesktopAction) =>
      readDesktop(
        reply,
        action,
        role,
        duration,
        (listing && action !== "desktop_sync") || action === "desktop_list",
        profile,
      ),
    [role, duration, listing, profile],
  );
  const { session, request } = useSetup<DesktopAction, DesktopSession>({
    status: "desktop_status",
    stop: "desktop_stop",
    read,
    lost,
    idle,
  });
  const displays = session.kind === "listed" ? session.displays : undefined;
  const stopping = session.kind === "active" && session.stopping;
  const main = useRef<HTMLElement>(null);
  const displayMenu = useRef<HTMLSelectElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    window.scrollTo(0, 0);
    (displayMenu.current ?? (stopping ? null : stop.current) ?? main.current)?.focus();
  }, [session.kind, stopping]);

  function findDisplays() {
    setSource(undefined);
    void request("desktop_list", active);
  }

  if (series) return <TestSeries role={role} back={back} />;
  if (session.kind === "idle" || session.kind === "listed") {
    return (
      <Screen ref={main} compact="desktop" centered>
        <DesktopHero host={host} fps={fps} mbps={mbps} />
        <div className="rounded-2xl border border-slate-200 bg-white shadow-sm dark:border-slate-700 dark:bg-slate-900">
          {controls}
          <fieldset
            className="min-w-0 space-y-[calc(0.5rem+var(--desktop-spacing))] px-4 py-[calc(0.5rem+var(--desktop-spacing))] sm:px-5"
            disabled={changing}
          >
            {host && (
              <DisplayPicker
                ref={displayMenu}
                displays={displays}
                source={source}
                select={setSource}
                find={findDisplays}
              />
            )}
            <StreamOptions
              profile={profile}
              bitrate={bitrate}
              changeBitrate={setBitrate}
              duration={duration}
              highResolution={supports1440(role, source)}
              changeProfile={setProfile}
              changeDuration={setDuration}
            />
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
                <Button
                  variant="secondary"
                  onClick={() => {
                    setSyncing(true);
                    void request("desktop_sync", active);
                  }}
                >
                  Sync saved reports
                </Button>
              )}
              {host && collect && <DiagnosticExport host />}
              {!host && <DiagnosticExport />}
            </div>
            {collect && (
              <p className="text-sm">
                Enable on both PCs. Save the last 20 runs locally and sync numeric reports to the paired
                laptop after each share. Sync saved reports also sends unmatched host attempts. Start on the
                gaming PC first. No screen content.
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
            disabled={!start || changing}
            aria-describedby="desktop-permission"
            onClick={(event) => {
              if (event.detail <= 1 && start) void request(start, active);
            }}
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

  const unknown = session.kind === "unknown";
  return (
    <Screen ref={main} centered>
      <p className="font-semibold text-teal-700 dark:text-teal-300">
        {syncing ? "Report recovery" : `Adapter ${adapter}`}
        {source && ` · ${displayName(source.display)}`}
        {!syncing &&
          !listing &&
          ` · ${durationLabels[duration]} · ${label} stream${experimental ? " (experimental)" : ""} · ${fps} fps target · ${mbps} Mbps target`}
      </p>
      {session.kind === "ended" ? (
        <DesktopResult
          history={session.history}
          role={role}
          settings={`${label} · ${fps} fps · ${mbps} Mbps target · ${durationLabels[duration]}`}
          result={session.result}
          fps={fps}
          experimental={experimental}
          back={back}
        />
      ) : (
        <>
          <div role={unknown ? "alert" : "status"}>
            <Heading>
              {unknown
                ? "Desktop status unavailable"
                : stopping
                  ? "Stopping"
                  : syncing
                    ? "Syncing saved reports"
                    : listing
                      ? "Finding displays"
                      : "Desktop session in progress"}
            </Heading>
          </div>
          <Actions align="end">
            {unknown && (
              <Button variant="secondary" onClick={() => void request("desktop_status")}>
                Check status
              </Button>
            )}
            <Button
              ref={stop}
              disabled={stopping}
              onClick={() => void request("desktop_stop", { kind: "active", stopping: true })}
            >
              {stopping ? "Stopping…" : "Stop"}
            </Button>
          </Actions>
          {unknown || stopping ? (
            <p>
              Decline open prompts. Check both devices and verify that capture, the player and the listener
              have stopped.
            </p>
          ) : syncing ? (
            <p>
              {host
                ? "Select Sync saved reports on the laptop within 30 seconds."
                : "Start sync on the gaming PC first."}{" "}
              Screen sharing stays off.
            </p>
          ) : listing ? (
            <p>Checking display information only. Capture stays off.</p>
          ) : (
            <>
              <p>
                Check the separate Windows prompt. Verify the paired device, program, resolution, frame rate,
                bitrate and duration before approving.
                {host
                  ? " Start on the laptop within 60 seconds of approval here. Then confirm the exact display in the capture window within 30 seconds."
                  : " The app finds the paired gaming PC after you approve. Wait for the PC owner to confirm the display. Video opens in a separate player."}
              </p>
              <p>
                Stay present. Stop if private content may appear.{" "}
                {host ? "Keep the Stop sharing control visible." : "You can also disconnect in the player."}
              </p>
            </>
          )}
          <Note>Closing this window also requests Stop.</Note>
        </>
      )}
    </Screen>
  );
}
