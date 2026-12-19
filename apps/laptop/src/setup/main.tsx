import { SetupWindow, Screen, Heading, Steps, Measurements, Actions, Button, Check } from "./Controls";
import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { measurements, outcome, progress, readSession, type Report, type Session } from "./session";
import { bridge, homeMode, liveRole, useSetup, type ReplayAction as Action } from "./bridge";
import { LiveSetup } from "./LiveSetup";
import "tailwindcss/index.css";

const replay = {
  status: "setup_status",
  stop: "setup_stop",
  idle: { kind: "idle" },
  lost: { kind: "unknown" },
  read: readSession,
} as const;

function Home({ start, previous }: { start: () => void; previous?: Report }) {
  const [ready, setReady] = useState(false);
  return (
    <>
      <Heading>Test your laptop setup</Heading>
      <p>
        Receive 600 synthetic pictures in a separate player. The target is 1920 × 1080 at 60 pictures/s. No
        desktop capture, audio or input.
      </p>
      <Steps>
        <span>
          <strong>On both devices</strong> confirm permission for this run, the paired devices, private LAN,
          reviewed programs and matching test files.
        </span>
        <span>
          <strong>On this laptop</strong> finish the approved decoder and display checks. Close other
          sessions.
        </span>
        <span>
          <strong>On the gaming PC</strong> start and approve the setup host. Start here during its 60-second
          listening window.
        </span>
      </Steps>
      {previous?.reason === "cleanup" ? (
        <p role="alert">
          Cleanup is unconfirmed. Stop both laptop programs, the host and listener. This window cannot start
          another test.
        </p>
      ) : previous ? (
        <p>
          Clear the last result before preparing a new test. Each attempt needs fresh approval on both
          devices.
        </p>
      ) : bridge ? (
        <>
          <Check checked={ready} change={setReady}>
            I have permission for this test and completed these checks.
          </Check>
          <Actions>
            <Button disabled={!ready} onClick={start}>
              Start setup test
            </Button>
            <span>Confirm the separate laptop prompt to connect.</span>
          </Actions>
        </>
      ) : (
        <p role="alert">Open the Windows setup window to run this test. Browser previews cannot connect.</p>
      )}
    </>
  );
}

function Summary({ report }: { report: Report }) {
  return (
    <>
      <Measurements rows={measurements(report)} />
      <p>
        Rate counts distinct successful GDI paints from local playback start to summary, including waits.
        Partial counts describe only that interval. Drops count submitted pictures without a paint.
      </p>
    </>
  );
}

type View = "home" | "result" | "summary";
type Request = (action: Action) => unknown;

function App() {
  const { session, request: send } = useSetup<Action, Session>(replay);
  const [view, setView] = useState<View>("result");
  const main = useRef<HTMLElement>(null);

  function request(action: Action) {
    setView("result");
    const stage = action === "setup_start" ? "checking" : action === "setup_stop" ? "stopping" : undefined;
    return send(action, stage ? { kind: "active", stage } : undefined);
  }

  useEffect(() => {
    main.current?.focus();
    window.scrollTo(0, 0);
  }, [session.kind, view]);

  const last = session.kind === "ended" ? session.report : undefined;
  return (
    <SetupWindow
      title="Laptop setup test"
      footer="Results stay in this window. Clear them or close the window to discard them."
    >
      <Screen ref={main}>
        {(session.kind === "idle" || (last && view === "home")) && (
          <Home previous={last} start={() => void request("setup_start")} />
        )}
        {session.kind === "active" && <ActiveSession session={session} request={request} />}
        {session.kind === "unknown" && (
          <>
            <div role="alert">
              <Heading>Test status unavailable</Heading>
            </div>
            <p>
              Stop the test or close this window. Verify both laptop programs, the host and its listener have
              stopped.
            </p>
            <Actions>
              <Button onClick={() => void request("setup_stop")}>Stop test</Button>
              <Button variant="secondary" onClick={() => void request("setup_status")}>
                Check status
              </Button>
            </Actions>
          </>
        )}
        {session.kind === "halted" && (
          <>
            <Heading>Start cancelled</Heading>
            <p>
              Stop arrived before the laptop test began. Stop the waiting host and close this window. A fresh
              attempt requires a new window and approval on both devices.
            </p>
          </>
        )}
        {session.kind === "blocked" && (
          <>
            <Heading>Further tests blocked</Heading>
            <p>
              Cleanup was unconfirmed. Stop both laptop programs, the host and listener. Close this window and
              verify cleanup before any new test.
            </p>
          </>
        )}
        {last && <ResultPanel last={last} view={view} setView={setView} request={request} />}
      </Screen>
    </SetupWindow>
  );
}

function ActiveSession({
  session,
  request,
}: {
  session: Extract<Session, { kind: "active" }>;
  request: Request;
}) {
  return (
    <>
      <div role="status">
        <Heading>{progress[session.stage]}</Heading>
      </div>
      <p>Approve only this test on the laptop. Look for color bars and a moving counter in the player.</p>
      <p>
        The launcher allows 120 seconds plus cleanup. Stop cancels the attempt, including a pending approval.
        Closing this window during a test requests the same stop.
      </p>
      <Button disabled={session.stage === "stopping"} onClick={() => void request("setup_stop")}>
        {session.stage === "stopping" ? "Stopping…" : "Stop test"}
      </Button>
    </>
  );
}

function ResultPanel({
  last,
  view,
  setView,
  request,
}: {
  last: Report;
  view: View;
  setView: (view: View) => void;
  request: Request;
}) {
  const [title, advice] = outcome(last);
  return (
    <>
      {view !== "home" && (
        <>
          <Heading>{view === "summary" ? "Last session" : title}</Heading>
          {view === "summary" && <strong>{title}</strong>}
          <p>{advice}</p>
          <p>Confirm both laptop programs, the gaming PC host and listener have stopped.</p>
          {view === "summary" && <Summary report={last} />}
        </>
      )}
      <Actions>
        {view !== "home" && <Button onClick={() => setView("home")}>Back to home</Button>}
        {view !== "summary" && (
          <Button variant="secondary" onClick={() => setView("summary")}>
            Last session
          </Button>
        )}
        <Button variant="secondary" onClick={() => void request("setup_clear")}>
          Clear result
        </Button>
      </Actions>
    </>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {liveRole === undefined && homeMode === undefined ? <App /> : <LiveSetup role={liveRole} />}
  </StrictMode>,
);
