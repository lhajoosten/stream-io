import { StrictMode, useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { measurements, outcome, progress, readSession, type Report, type Session } from "./session";
import "./setup.css";

type Action = "setup_start" | "setup_status" | "setup_stop" | "setup_clear";
type Bridge = { invoke(action: Action): Promise<unknown> };
// The pinned Tauri runtime supplies this argument-free bridge in the
// dedicated binary. Never fall back to a browser simulation or network.
const bridge = (window as Window & { __TAURI_INTERNALS__?: Bridge }).__TAURI_INTERNALS__;

function Home({ start, previous }: { start: () => void; previous?: Report }) {
  const [ready, setReady] = useState(false);
  return (
    <>
      <h1>Test your laptop setup</h1>
      <p>
        Receive 600 synthetic pictures in a separate player. The target is 1920 × 1080 at 60 pictures/s. No
        desktop capture, audio or input.
      </p>
      <ol>
        <li>
          <strong>On both devices</strong> confirm permission for this run, the paired devices, private LAN,
          reviewed programs and matching test files.
        </li>
        <li>
          <strong>On this laptop</strong> finish the approved decoder and display checks. Close other
          sessions.
        </li>
        <li>
          <strong>On the gaming PC</strong> start and approve the setup host. Start here during its 60-second
          listening window.
        </li>
      </ol>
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
          <label>
            <input type="checkbox" checked={ready} onChange={(event) => setReady(event.target.checked)} />
            I have permission for this test and completed these checks.
          </label>
          <div className="actions">
            <button disabled={!ready} onClick={start}>
              Start setup test
            </button>
            <span>Confirm the separate laptop prompt to connect.</span>
          </div>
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
      <dl>
        {measurements(report).map(([stage, result]) => (
          <div key={stage}>
            <dt>{stage}</dt>
            <dd>{result}</dd>
          </div>
        ))}
      </dl>
      <p>
        Rate counts distinct successful GDI paints from local playback start to summary, including waits.
        Partial counts describe only that interval. Drops count submitted pictures without a paint.
      </p>
    </>
  );
}

function App() {
  const [session, setSession] = useState<Session>({ kind: "idle" });
  const [view, setView] = useState<"home" | "result" | "summary">("home");
  const pending = useRef<{ action: Action } | null>(null);
  const main = useRef<HTMLElement>(null);

  // Stop supersedes a pending start or status request without waiting for
  // its reply. Ignore both stale responses and errors, even on a later run.
  const request = useCallback(async (action: Action) => {
    if (pending.current && (action !== "setup_stop" || pending.current.action === "setup_stop")) return;
    const ticket = { action };
    pending.current = ticket;
    if (action === "setup_start") setSession({ kind: "active", stage: "checking" });
    if (action === "setup_stop") setSession({ kind: "active", stage: "stopping" });
    try {
      if (!bridge) throw new Error();
      const reply = await bridge.invoke(action);
      if (pending.current !== ticket) return;
      const next = readSession(reply);
      setView(next.kind === "ended" ? "result" : "home");
      setSession(next);
    } catch {
      if (pending.current === ticket) setSession({ kind: "unknown" });
    } finally {
      if (pending.current === ticket) pending.current = null;
    }
  }, []);

  useEffect(() => {
    if (session.kind !== "active") return;
    const timer = window.setTimeout(() => void request("setup_status"), 250);
    return () => window.clearTimeout(timer);
  }, [session, request]);

  useEffect(() => {
    main.current?.focus();
    window.scrollTo(0, 0);
  }, [session.kind, view]);

  const last = session.kind === "ended" ? session.report : undefined;
  const [title, advice] = last ? outcome(last) : [];
  return (
    <>
      <header>
        <strong>
          Stream <em>I/O</em>
        </strong>
        <span>Laptop setup test</span>
      </header>
      <main ref={main} tabIndex={-1}>
        {(session.kind === "idle" || (last && view === "home")) && (
          <Home previous={last} start={() => void request("setup_start")} />
        )}
        {session.kind === "active" && (
          <>
            <div role="status">
              <h1>{progress[session.stage]}</h1>
            </div>
            <p>
              Approve only this test on the laptop. Look for color bars and a moving counter in the player.
            </p>
            <p>
              The launcher allows 120 seconds plus cleanup. Stop cancels the attempt, including a pending
              approval. Closing this window during a test requests the same stop.
            </p>
            <button disabled={session.stage === "stopping"} onClick={() => void request("setup_stop")}>
              {session.stage === "stopping" ? "Stopping…" : "Stop test"}
            </button>
          </>
        )}
        {session.kind === "unknown" && (
          <>
            <h1 role="alert">Test status unavailable</h1>
            <p>
              Stop the test or close this window. Verify both laptop programs, the host and its listener have
              stopped.
            </p>
            <div className="actions">
              <button onClick={() => void request("setup_stop")}>Stop test</button>
              <button className="secondary" onClick={() => void request("setup_status")}>
                Check status
              </button>
            </div>
          </>
        )}
        {session.kind === "halted" && (
          <>
            <h1>Start cancelled</h1>
            <p>
              Stop arrived before the laptop test began. Stop the waiting host and close this window. A fresh
              attempt requires a new window and approval on both devices.
            </p>
          </>
        )}
        {session.kind === "blocked" && (
          <>
            <h1>Further tests blocked</h1>
            <p>
              Cleanup was unconfirmed. Stop both laptop programs, the host and listener. Close this window and
              verify cleanup before any new test.
            </p>
          </>
        )}
        {last && (
          <>
            {view !== "home" && (
              <>
                <h1>{view === "summary" ? "Last session" : title}</h1>
                {view === "summary" && <strong>{title}</strong>}
                <p>{advice}</p>
                <p>Confirm both laptop programs, the gaming PC host and listener have stopped.</p>
                {view === "summary" && <Summary report={last} />}
              </>
            )}
            <div className="actions">
              {view !== "home" && <button onClick={() => setView("home")}>Back to home</button>}
              {view !== "summary" && (
                <button className="secondary" onClick={() => setView("summary")}>
                  Last session
                </button>
              )}
              <button className="secondary" onClick={() => void request("setup_clear")}>
                Clear result
              </button>
            </div>
          </>
        )}
      </main>
      <footer>Results stay in this window. Clear them or close the window to discard them.</footer>
    </>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
