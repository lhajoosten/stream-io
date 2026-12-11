import { Fragment, StrictMode, useEffect, useRef, useState, type ComponentType, type PropsWithChildren } from "react";
import { createRoot } from "react-dom/client";
import { Icon } from "./Icon";
import { Landscape } from "./Landscape";
import { Appearance, ThemePicker, useAppearance } from "./ThemePicker";
import "./style.css";
import { Everyday, type Role } from "./everyday";

const hosts = [
  { id: "desktop", name: "Windows desktop", available: true },
  { id: "spare", name: "Spare desktop", available: false },
  { id: "living-room", name: "Living room demo PC", available: true },
] as const;

type Host = (typeof hosts)[number];
type Session =
  | { kind: "idle"; notice?: "canceled" | "switched" }
  | { kind: "pending"; host: Host; mode: "connect" | "reconnect" | "retry"; timeout: boolean }
  | { kind: "error"; host: Host; reason: "timeout" | "interrupted" | "exhausted" }
  | { kind: "preview"; host: Host };

const DEMO_CONNECT_MS = 650;
const DEMO_TIMEOUT_MS = 2000;
const errors = {
  timeout: { title: "Connection timed out", hint: "You can retry this demo host once." },
  interrupted: { title: "Preview interrupted", hint: "Retry to reopen the local illustration." },
  exhausted: { title: "Connection timed out again", hint: "No retries left. Return to the host picker." },
};

function App({ Accounts }: { Accounts?: ComponentType<PropsWithChildren> }) {
  const [role, setRole] = useState<Role | null>(Accounts ? "laptop" : null);
  const [returning, setReturning] = useState(false);
  const laptop = useAppearance("laptop");
  const host = useAppearance("host");
  const appearance = role === "host" ? host : laptop;
  const Entry = Accounts ?? Fragment;

  return (
    <Appearance.Provider value={appearance}>
      <Entry>
        {role
          ? <Everyday role={role} setRole={setRole} appearance={appearance} onDemo={() => { setReturning(true); setRole(null); }} />
          : <Demo onOpen={setRole} returning={returning} />}
      </Entry>
    </Appearance.Provider>
  );
}

function Demo({ onOpen, returning }: { onOpen: (role: Role) => void; returning: boolean }) {
  const [selected, setSelected] = useState<Host>(hosts[0]);
  const [session, setSession] = useState<Session>({ kind: "idle" });
  const [actionsOpen, setActionsOpen] = useState(false);
  const action = useRef<HTMLButtonElement>(null);
  const actionsTrigger = useRef<HTMLButtonElement>(null);
  const selectedHost = useRef<HTMLButtonElement>(null);
  const previousKind = useRef<Session["kind"]>("idle");

  const active = session.kind === "preview";
  const pending = session.kind === "pending";
  const error = session.kind === "error" ? errors[session.reason] : undefined;
  const exhausted = session.kind === "error" && session.reason === "exhausted";
  let actionLabel = "Connect to demo";
  let context: string = selected.name;
  let tag = "STANDBY";
  let hint = selected.available ? "Connect to view the sample scene." : "Select an available demo host.";
  let status: string;
  if (session.kind === "preview") {
    actionLabel = "Disconnect";
    context = session.host.name + " · Local illustration, not video";
    tag = "SYNTHETIC SCENE";
    status = "Demo preview active";
  } else if (session.kind === "pending") {
    actionLabel = "Cancel";
    if (session.timeout) context = "Simulating a timeout";
    tag = "DEMO CONNECTION";
    hint = "Waiting for the local demo.";
    const progress = { connect: "Connecting to", reconnect: "Reconnecting to", retry: "Retrying" };
    status = `${progress[session.mode]} demo host: ${session.host.name}`;
  } else if (session.kind === "error") {
    actionLabel = exhausted ? "Back to host picker" : `Retry ${session.host.name}`;
    context = "Simulated demo failure";
    tag = "DEMO ERROR";
    hint = errors[session.reason].hint;
    status = `${errors[session.reason].title} · ${session.host.name}${exhausted ? " · No retries left" : ""}`;
  } else if (session.notice === "canceled") status = "Demo connection canceled";
  else if (session.notice === "switched") status = "Choose a demo host";
  else status = selected.available ? "Ready to preview" : "Demo host unavailable";

  useEffect(() => {
    if (session.kind !== "pending") return;
    const { host, mode, timeout } = session;
    const timer = window.setTimeout(() => {
      setSession((current) => {
        // Each attempt owns a fresh pending object, even on the same host.
        if (current !== session) return current;
        if (timeout) return { kind: "error", host, reason: mode === "retry" ? "exhausted" : "timeout" };
        return { kind: "preview", host };
      });
    }, timeout ? DEMO_TIMEOUT_MS : DEMO_CONNECT_MS);
    return () => window.clearTimeout(timer);
  }, [session]);

  useEffect(() => {
    const previous = previousKind.current;
    if (previous === session.kind) return;
    previousKind.current = session.kind;
    // Removing Cancel leaves focus on the body unless the user moved it.
    if (previous === "pending" && document.activeElement !== document.body) return;
    if (session.kind === "idle" && session.notice === "switched") selectedHost.current?.focus();
    else action.current?.focus();
  }, [session]);

  function selectHost(host: Host) {
    if (session.kind !== "idle") return;
    setSelected(host);
    setSession({ kind: "idle" });
  }

  function beginPreview(simulateTimeout = false) {
    if (session.kind === "pending") return;
    if (session.kind === "error" && session.reason === "exhausted") return;
    const host = session.kind === "idle" ? selected : session.host;
    if (!host.available) return;
    const mode = session.kind === "idle" ? "connect" : session.kind === "preview" ? "reconnect" : "retry";
    const timeout = session.kind === "error" ? session.reason === "timeout" : simulateTimeout;
    setActionsOpen(false);
    // The local illustration is owned by preview state. Leaving it releases
    // it in this commit; the next illustration enters only after the timer.
    setSession((current) =>
      current === session ? { kind: "pending", host, mode, timeout } : current,
    );
  }

  function interruptPreview() {
    if (session.kind !== "preview") return;
    setActionsOpen(false);
    setSession((current) =>
      current === session ? { kind: "error", host: session.host, reason: "interrupted" } : current,
    );
  }

  function stopPreview(switchHost = false) {
    setActionsOpen(false);
    setSession((current) => {
      if (current !== session) return current;
      if (switchHost && (current.kind === "preview" || current.kind === "error")) return { kind: "idle", notice: "switched" };
      if (current.kind === "pending") return { kind: "idle", notice: "canceled" };
      if (current.kind === "preview") return { kind: "idle" };
      return current;
    });
  }

  return (
    <main
      className="shell"
      onMouseDownCapture={(event) => {
        // A second press may land outside the footer when actions collapse.
        if (event.detail > 1 && document.activeElement === action.current) event.preventDefault();
      }}
      onKeyDown={(event) => {
        // Holding a key through a focus change must not activate its new target.
        if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
      }}
    >
      <header className="topbar demo-bar">
        <a className="brand" href="./" aria-label="Stream I/O demo home">
          <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>
          Stream I/O
        </a>
        <span className="client"><Icon name="laptop" /> Laptop client</span>
        <span className="mode"><Icon name="offline" /> Offline demo</span>
        <nav className="practice-entry" aria-label="Local simulations">
          <button type="button" autoFocus={returning} disabled={session.kind !== "idle"} onClick={() => onOpen("laptop")}>
            <Icon name="laptop" /> Everyday play
          </button>
          <button type="button" disabled={session.kind !== "idle"} onClick={() => onOpen("host")}>
            <Icon name="monitor" /> Host center
          </button>
        </nav>
        {/* Keep the pending keyboard path between Cancel and Home. */}
        <ThemePicker disabled={pending} />
      </header>

      <section className="intro demo-intro" aria-labelledby="heading">
        <h1 id="heading">Connect to a host</h1>
        <p>Select a demo device for a local preview.</p>
      </section>

      <div className="workspace">
        <section className="hosts" aria-labelledby="hosts-heading">
          <div className="hosts-head">
            <h2 id="hosts-heading">Demo hosts</h2>
            <span className="count">{hosts.filter((host) => host.available).length} available</span>
          </div>
          <div className="host-list">
            {hosts.map((host) => (
              <button
                type="button" className="host" key={host.id}
                aria-label={host.name} aria-describedby={host.id} aria-pressed={selected.id === host.id}
                ref={selected.id === host.id ? selectedHost : undefined}
                disabled={session.kind !== "idle"} onClick={() => selectHost(host)}
              >
                <span className="host-icon"><Icon name="monitor" /></span>
                <span className="host-copy">
                  <strong>{host.name}</strong>
                  <small id={host.id}>
                    <span className={host.available ? "host-dot ready" : "host-dot"} aria-hidden="true" />
                    {host.available ? "Available" : "Offline"}
                  </small>
                </span>
                {selected.id === host.id && <span className="selected"><Icon name="check" /></span>}
              </button>
            ))}
          </div>
          <p className="local-note"><Icon name="info" /> Demo hosts are fictional. No real device is contacted.</p>
        </section>

        <section className="viewer" aria-labelledby="preview-heading">
          <div className={active ? "viewport active" : "viewport"} data-testid="preview">
            <Landscape key={active ? "scene" : "backdrop"} active={active} />
            {active && <span className="scene-label">{tag}</span>}
            {!active && (
              <div className="empty-view">
                <span className="phase">
                  <Icon name={error ? "warning" : pending ? "clock" : "pause"} />{tag}
                </span>
                <h2 id="preview-heading">{error?.title ?? (pending ? "Opening preview" : "No preview open")}</h2>
                <p>{hint}</p>
              </div>
            )}
            {active && <h2 className="sr-only" id="preview-heading">Synthetic scene preview</h2>}
          </div>
          <footer
            onClickCapture={(event) => {
              // Ignore repeated clicks on a control whose purpose just changed.
              if (event.detail > 1) event.stopPropagation();
            }}
            onKeyDown={(event) => {
              if (event.key === "Escape" && actionsOpen) {
                event.preventDefault();
                setActionsOpen(false);
                actionsTrigger.current?.focus();
              }
            }}
          >
            <div className="controls">
              <div className="summary">
                <span className="status" role="status">{status}</span>
                <p>{context}</p>
              </div>
              <div className="control-actions">
                {/* A press on Cancel must not complete on Retry or Disconnect. */}
                <button
                  key={session.kind}
                  ref={action}
                  type="button"
                  className={active || pending ? "action secondary" : "action"}
                  onClick={() => {
                    if (active || pending) stopPreview();
                    else if (exhausted) stopPreview(true);
                    else beginPreview();
                  }}
                  disabled={session.kind === "idle" && !selected.available}
                >
                  {!exhausted && <Icon name={pending || active ? "close" : error ? "retry" : "play"} />}
                  {actionLabel}
                </button>
                {session.kind === "idle" && selected.available && (
                  <button type="button" className="action secondary" onClick={() => beginPreview(true)}>
                    <Icon name="clock" /> Simulate timeout
                  </button>
                )}
                {error && !exhausted && (
                  <button type="button" className="action secondary" onClick={() => stopPreview(true)}>
                    Back to host picker
                  </button>
                )}
                {active && (
                  <button
                    ref={actionsTrigger}
                    type="button"
                    className="action secondary"
                    aria-expanded={actionsOpen}
                    aria-controls="connection-actions"
                    onClick={() => setActionsOpen((open) => !open)}
                  >
                    Connection actions <Icon name="down" />
                  </button>
                )}
              </div>
            </div>
            {session.kind === "preview" && (
              <div id="connection-actions" className="connection-actions" hidden={!actionsOpen}>
                <button type="button" className="action secondary" onClick={() => beginPreview()}>
                  Reconnect to {session.host.name}
                </button>
                <button type="button" className="action secondary" onClick={() => stopPreview(true)}>
                  Switch host
                </button>
                <button type="button" className="action secondary" onClick={interruptPreview}>
                  Simulate interruption
                </button>
              </div>
            )}
          </footer>
        </section>
      </div>
    </main>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("Missing application root");
const client = createRoot(root);
// Vite eliminates this import (including the API and QR renderer) from the offline build.
if (import.meta.env.MODE === "accounts") {
  document.title = "Stream I/O";
  void import("./accounts").then(({ Accounts }) => client.render(<StrictMode><App Accounts={Accounts} /></StrictMode>));
} else {
  client.render(<StrictMode><App /></StrictMode>);
}
