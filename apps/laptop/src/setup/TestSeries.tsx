import { useEffect, useRef } from "react";
import { Actions, Button, Heading, Measurements, Note, Screen } from "./Controls";
import { DiagnosticExport } from "./DiagnosticExport";
import { DisplayPicker } from "./StreamOptions";
import { FrameHistory } from "./FrameHistory";
import { FrameTimings } from "./FrameTimings";
import { displayName } from "./desktop";
import type { Role } from "./live";
import { useTestSeriesSession } from "./useTestSeriesSession";

export function TestSeries({ role, back }: { role: Role; back: () => void }) {
  const {
    host,
    source,
    select,
    rate,
    listing,
    session,
    result,
    unknown,
    stopping,
    settings,
    start,
    blocked,
    canAllow,
    allow,
    checkStatus,
    stop,
    findDisplays,
  } = useTestSeriesSession(role);
  const main = useRef<HTMLElement>(null);
  const picker = useRef<HTMLSelectElement>(null);
  useEffect(() => {
    (picker.current ?? main.current)?.focus();
  }, [session.kind]);
  if (unknown || session.kind === "active")
    return (
      <Screen ref={main} centered>
        <Heading>
          {unknown
            ? "Check test status"
            : stopping
              ? "Stopping"
              : listing
                ? "Finding displays"
                : host
                  ? "Laptop tests enabled"
                  : "Running test"}
        </Heading>
        {host && source && (
          <>
            <strong>{displayName(source.display)}</strong>
            <p>
              The paired laptop can start consecutive 15-second tests at 60 or 120 Mbps while this window is
              open. Your whole display is visible during each test. Stop ends permission.
            </p>
          </>
        )}
        {!host && (
          <>
            <strong>{settings}</strong>
            <p>Keep this window open while the player runs and both reports sync.</p>
          </>
        )}
        <Actions>
          {unknown && <Button onClick={checkStatus}>Check status</Button>}
          <Button disabled={stopping} onClick={stop}>
            {host && source ? "Stop allowing tests" : "Stop"}
          </Button>
        </Actions>
      </Screen>
    );
  return (
    <Screen ref={main} centered>
      <p className="font-semibold text-teal-700 dark:text-teal-300">
        Test series · 1440p · 120 fps · 15 seconds
      </p>
      <Heading>
        {host
          ? result
            ? "Laptop tests disabled"
            : "Allow tests from your laptop"
          : result
            ? result.reason === "complete"
              ? "Test complete"
              : "Test interrupted"
            : "Test your stream"}
      </Heading>
      {blocked ? (
        <Note>Check that both devices have stopped and reopen Stream I/O before testing again.</Note>
      ) : host && !result ? (
        <>
          <DisplayPicker
            ref={picker}
            displays={session.kind === "listed" ? session.displays : undefined}
            source={source}
            select={select}
            find={findDisplays}
          />
          <p>
            Choose a 2560 × 1440 display. The paired laptop can view everything on it, including
            notifications, at 60 or 120 Mbps and collect diagnostics. No audio or input.
          </p>
          <Note>Permission lasts until you stop, close the app, change the display or revoke pairing.</Note>
        </>
      ) : !host && !result ? (
        <p>
          On your gaming PC, open Test series and allow one display. Then start each run here. Both PCs
          collect diagnostics automatically.
        </p>
      ) : null}
      {result && session.kind === "ended" && (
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
              {result.reason === "failed" || result.reason === "timeout"
                ? `${result.reason} · ${result.stage}`
                : result.reason === "cancelled"
                  ? "Stopped"
                  : result.reason}
              .{" "}
              {host
                ? "Check the chosen display before enabling again."
                : "Check the gaming PC has Test series enabled and both apps are paired."}
            </Note>
          )}
          {!host && <strong>{settings}</strong>}
          {session.history && (
            <>
              <Note>
                {session.history.collection === "paired"
                  ? "Both reports saved on this laptop."
                  : "Check runs.csv in the ZIP for missing reports."}
              </Note>
              <FrameHistory
                history={session.history}
                role={role}
                settings={host ? "Test series" : settings}
                result={result}
              />
            </>
          )}
          {!blocked && <DiagnosticExport host={host} />}
        </>
      )}
      {!blocked && (
        <Actions align="end">
          <Button variant="secondary" onClick={back}>
            Back to home
          </Button>
          {host
            ? !result && (
                <Button disabled={!canAllow} onClick={allow}>
                  Allow laptop tests
                </Button>
              )
            : ([60, 120] as const).map((value) => (
                <Button
                  key={value}
                  variant={value === rate ? "primary" : "secondary"}
                  onClick={() => start(value)}
                >
                  {result && rate === value ? "Repeat" : "Run"} at {value} Mbps
                </Button>
              ))}
        </Actions>
      )}
    </Screen>
  );
}
