import { TestSeries } from "./TestSeries";
import { DiagnosticExport } from "./DiagnosticExport";
import { DesktopResult } from "./DesktopResult";
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useDesktopSession } from "./useDesktopSession";
import { Actions, Button, Heading, Note, Screen } from "./Controls";
import { displayName, durationLabels } from "./desktop";
import { DesktopHero } from "./DesktopHero";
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
        {...props}
        display={state.display}
        options={state.options}
        summary={state.summary}
        commands={state.commands}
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
type ReadyDesktopProps = Props &
  Pick<DesktopState, "display" | "options" | "summary" | "commands"> & {
    main: RefObject<HTMLElement | null>;
    displayMenu: RefObject<HTMLSelectElement | null>;
    setSeries: (value: boolean) => void;
  };

function ReadyDesktop({
  role,
  collect,
  setCollect,
  changing,
  controls,
  motion,
  display,
  options,
  summary,
  commands,
  main,
  displayMenu,
  setSeries,
}: ReadyDesktopProps) {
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
