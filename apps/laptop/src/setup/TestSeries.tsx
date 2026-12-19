import { useEffect, useRef, type RefObject } from "react";
import { Actions, Button, Heading, Measurements, Note, Screen } from "./Controls";
import { DiagnosticExport } from "./DiagnosticExport";
import { DisplayPicker } from "./StreamOptions";
import { FrameHistory } from "./FrameHistory";
import { FrameTimings } from "./FrameTimings";
import { displayName } from "./desktop";
import type { Role } from "./live";
import { useTestSeriesSession } from "./useTestSeriesSession";

type SeriesState = ReturnType<typeof useTestSeriesSession>;
type ActiveSeriesProps = { role: Role } & Pick<SeriesState, "display" | "run" | "status">;

export function TestSeries({ role, back }: { role: Role; back: () => void }) {
  const state = useTestSeriesSession(role);
  const main = useRef<HTMLElement>(null);
  const picker = useRef<HTMLSelectElement>(null);
  useEffect(() => {
    (picker.current ?? main.current)?.focus();
  }, [state.status.session.kind]);
  const active = state.status.unknown || state.status.session.kind === "active";
  return (
    <Screen ref={main} centered>
      {active ? (
        <ActiveSeries role={role} display={state.display} run={state.run} status={state.status} />
      ) : (
        <ReadySeries
          role={role}
          display={state.display}
          run={state.run}
          status={state.status}
          back={back}
          picker={picker}
        />
      )}
    </Screen>
  );
}

function activeHeading(role: Role, status: SeriesState["status"]) {
  if (status.unknown) return "Check test status";
  if (status.stopping) return "Stopping";
  if (status.listing) return "Finding displays";
  return role === "host" ? "Laptop tests enabled" : "Running test";
}

function ActiveSeries({ role, display, run, status }: ActiveSeriesProps) {
  const host = role === "host";
  return (
    <>
      <Heading>{activeHeading(role, status)}</Heading>
      {host && display.source && (
        <>
          <strong>{displayName(display.source.display)}</strong>
          <p>
            The paired laptop can start consecutive 15-second tests at 60 or 120 Mbps while this window is
            open. Your whole display is visible during each test. Stop ends permission.
          </p>
        </>
      )}
      {!host && (
        <>
          <strong>{run.settings}</strong>
          <p>Keep this window open while the player runs and both reports sync.</p>
        </>
      )}
      <Actions>
        {status.unknown && <Button onClick={status.checkStatus}>Check status</Button>}
        <Button disabled={status.stopping} onClick={status.stop}>
          {host && display.source ? "Stop allowing tests" : "Stop"}
        </Button>
      </Actions>
    </>
  );
}

type EndedSession = Extract<SeriesState["status"]["session"], { kind: "ended" }>;

function readyHeading(role: Role, result: EndedSession["result"] | undefined) {
  if (role === "host") return result ? "Laptop tests disabled" : "Allow tests from your laptop";
  if (!result) return "Test your stream";
  return result.reason === "complete" ? "Test complete" : "Test interrupted";
}

function ReadySeries({
  role,
  display,
  run,
  status,
  back,
  picker,
}: ActiveSeriesProps & { back: () => void; picker: RefObject<HTMLSelectElement | null> }) {
  const ended = status.session.kind === "ended" ? status.session : undefined;
  const result = ended?.result;
  return (
    <>
      <p className="font-semibold text-teal-700 dark:text-teal-300">
        Test series · 1440p · 120 fps · 15 seconds
      </p>
      <Heading>{readyHeading(role, result)}</Heading>
      {status.blocked ? (
        <Note>Check that both devices have stopped and reopen Stream I/O before testing again.</Note>
      ) : (
        !result && <SeriesIntro role={role} display={display} picker={picker} />
      )}
      {ended && <SeriesResult role={role} session={ended} settings={run.settings} blocked={status.blocked} />}
      {!status.blocked && <SeriesActions role={role} run={run} hasResult={!!result} back={back} />}
    </>
  );
}

function SeriesIntro({
  role,
  display,
  picker,
}: {
  role: Role;
  display: SeriesState["display"];
  picker: RefObject<HTMLSelectElement | null>;
}) {
  if (role === "host")
    return (
      <>
        <DisplayPicker ref={picker} {...display} />
        <p>
          Choose a 2560 × 1440 display. The paired laptop can view everything on it, including notifications,
          at 60 or 120 Mbps and collect diagnostics. No audio or input.
        </p>
        <Note>Permission lasts until you stop, close the app, change the display or revoke pairing.</Note>
      </>
    );
  return (
    <p>
      On your gaming PC, open Test series and allow one display. Then start each run here. Both PCs collect
      diagnostics automatically.
    </p>
  );
}

function SeriesResult({
  role,
  session,
  settings,
  blocked,
}: {
  role: Role;
  session: EndedSession;
  settings: string;
  blocked: boolean;
}) {
  const { result, history } = session;
  const host = role === "host";
  return (
    <>
      {result.reason === "complete" ? (
        <>
          <Measurements
            rows={[
              ["Pictures exchanged", String(result.pictures)],
              ["Skipped ticks", String(result.skipped)],
              ["Longest skip", String(result.longestSkip) + " ticks"],
            ]}
          />
          <FrameTimings result={result} fps={120} />
        </>
      ) : (
        <Note>
          {interruptionLabel(result)}.{" "}
          {host
            ? "Check the chosen display before enabling again."
            : "Check the gaming PC has Test series enabled and both apps are paired."}
        </Note>
      )}
      {!host && <strong>{settings}</strong>}
      {history && (
        <>
          <Note>
            {history.collection === "paired"
              ? "Both reports saved on this laptop."
              : "Check runs.csv in the ZIP for missing reports."}
          </Note>
          <FrameHistory
            history={history}
            role={role}
            settings={host ? "Test series" : settings}
            result={result}
          />
        </>
      )}
      {!blocked && <DiagnosticExport host={host} />}
    </>
  );
}

function interruptionLabel(result: EndedSession["result"]) {
  if (result.reason === "failed" || result.reason === "timeout") return `${result.reason} · ${result.stage}`;
  return result.reason === "cancelled" ? "Stopped" : result.reason;
}

function SeriesActions({
  role,
  run,
  hasResult,
  back,
}: {
  role: Role;
  run: SeriesState["run"];
  hasResult: boolean;
  back: () => void;
}) {
  return (
    <Actions align="end">
      <Button variant="secondary" onClick={back}>
        Back to home
      </Button>
      {role === "host"
        ? !hasResult && (
            <Button disabled={!run.canAllow} onClick={run.allow}>
              Allow laptop tests
            </Button>
          )
        : ([60, 120] as const).map((value) => (
            <Button
              key={value}
              disabled={!run.canRun}
              variant={value === run.rate ? "primary" : "secondary"}
              onClick={() => run.start(value)}
            >
              {hasResult && run.rate === value ? "Repeat" : "Run"} at {value} Mbps
            </Button>
          ))}
    </Actions>
  );
}
