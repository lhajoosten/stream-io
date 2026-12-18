import { useCallback, useEffect, useRef, useState } from "react";
import { Actions, Button, Heading, Measurements, Note, Screen } from "./Controls";
import { DiagnosticExport } from "./DiagnosticExport";
import { DisplayPicker } from "./StreamOptions";
import { FrameHistory } from "./FrameHistory";
import { FrameTimings } from "./FrameTimings";
import {
  displayName,
  readDesktop,
  supports1440,
  type DesktopAction,
  type DesktopSession,
  type Source,
} from "./desktop";
import type { Role } from "./live";
import { useSetup } from "./bridge";

const idle = { kind: "idle" } as const;
const lost = { kind: "unknown" } as const;
const active = { kind: "active", stopping: false } as const;

export function TestSeries({ role, back }: { role: Role; back: () => void }) {
  const host = role === "host";
  const [source, select] = useState<Source>();
  const [rate, setRate] = useState<60 | 120>(60);
  const listing = host && !source;
  const read = useCallback(
    (reply: unknown, action: DesktopAction) => readDesktop(reply, action, role, "trial", listing, "1440p120"),
    [role, listing],
  );
  const { session, request } = useSetup<DesktopAction, DesktopSession>({
    status: "desktop_status",
    stop: "desktop_stop",
    read,
    lost,
    idle,
  });
  const main = useRef<HTMLElement>(null);
  const picker = useRef<HTMLSelectElement>(null);
  useEffect(() => {
    (picker.current ?? main.current)?.focus();
  }, [session.kind]);
  const result = session.kind === "ended" ? session.result : undefined;
  const unknown = session.kind === "unknown";
  const stopping = session.kind === "active" && session.stopping;
  const settings = `1440p · 120 fps · ${rate} Mbps · 15 seconds`;
  const start = (next: 60 | 120) => {
    setRate(next);
    void request(next === 60 ? "desktop_test_60" : "desktop_test_120", active);
  };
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
          {unknown && <Button onClick={() => void request("desktop_status")}>Check status</Button>}
          <Button
            disabled={stopping}
            onClick={() => void request("desktop_stop", { kind: "active", stopping: true })}
          >
            {host && source ? "Stop allowing tests" : "Stop"}
          </Button>
        </Actions>
      </Screen>
    );
  const blocked =
    result?.reason === "cleanup" || result?.reason === "busy" || result?.reason === "unavailable";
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
            find={() => {
              select(undefined);
              void request("desktop_list", active);
            }}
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
                <Button
                  disabled={!source || !supports1440(role, source)}
                  onClick={() => {
                    if (source) void request(`desktop_allow_${source.index}`, active);
                  }}
                >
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
