import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";

const hosts = [
  { id: "desktop", name: "Windows desktop", detail: "Primary demo device", available: true },
  { id: "spare", name: "Spare desktop", detail: "Offline example", available: false },
  { id: "living-room", name: "Living room demo PC", detail: "Second fictional device", available: true },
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

function DisplayIcon() {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5">
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M12 16v4m-4 0h8M7 8h3" strokeLinecap="round" />
    </svg>
  );
}

function PreviewArtwork() {
  return (
    <svg className="artwork" aria-hidden="true" viewBox="0 0 900 500" preserveAspectRatio="xMidYMid slice">
      <defs>
        <linearGradient id="sky" x2="0" y2="1">
          <stop stopColor="#0d1730" />
          <stop offset="1" stopColor="#675970" />
        </linearGradient>
        <radialGradient id="halo">
          <stop stopColor="#efab86" stopOpacity=".4" />
          <stop offset="1" stopColor="#efab86" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="terrain" x2="0" y2="1">
          <stop stopColor="#2b3146" />
          <stop offset="1" stopColor="#121927" />
        </linearGradient>
        <pattern id="grid" width="40" height="40" patternUnits="userSpaceOnUse">
          <path d="M40 0H0V40" fill="none" stroke="#bfd3eb" strokeOpacity=".14" />
        </pattern>
      </defs>
      <path fill="url(#sky)" d="M0 0h900v500H0z" />
      <ellipse cx="626" cy="199" rx="258" ry="207" fill="url(#halo)" />
      <circle cx="626" cy="198" r="52" fill="#e99f85" />
      <path fill="#575471" d="M0 283l123-112 83 63 96-20 90 91 132-58 58 44 135-39 97 55 86-47v240H0z" />
      <path fill="#3c4259" d="M0 323l133-38 87 36 78-97 44 36 55 38 60-7 108 56 209-32 58 20 68-76v241H0z" />
      <path fill="url(#terrain)" d="M0 387l106-20 109 10 101-26 69 14 35-33 86-6 129 25 110 17 155-22v154H0z" />
      <path fill="#8f8aa2" fillOpacity=".42" d="M446 350l39 5 41 16-28 12 70 28 93 89h-128l-18-60-69-30 47-27-23-21z" />
      <path fill="#151d2b" d="M0 430l115-26 120 18 98-18 126 36 59 60H0zm900-21l-97-15-63 48-44 58h204z" />
      <path fill="url(#grid)" d="M0 0h900v500H0z" />
      <g fill="#e4edff" fillOpacity=".55">
        <circle cx="108" cy="96" r="2" /><circle cx="320" cy="67" r="1" />
        <circle cx="492" cy="111" r="1.5" /><circle cx="738" cy="114" r="1" />
        <circle cx="782" cy="181" r="1.5" /><circle cx="248" cy="159" r="1.5" />
      </g>
    </svg>
  );
}

function App() {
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
  let context = selected.name + " · Demo device";
  let tag = "STANDBY";
  let hint = selected.available ? "Connect to view a local sample." : "Select an available demo host.";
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
      <header className="topbar">
        <a className="brand" href="./" aria-label="Stream I/O demo home">
          <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>
          Stream I/O
        </a>
        <span className="mode"><span /> Offline demo</span>
      </header>

      <section className="intro" aria-labelledby="heading">
        <p className="eyebrow">LAPTOP CLIENT</p>
        <h1 id="heading">Connect to a host</h1>
        <p>Try the laptop experience with demo devices. No real host is contacted.</p>
      </section>

      <div className="workspace">
        <section className="hosts" aria-labelledby="hosts-heading">
          <div className="hosts-head">
            <h2 id="hosts-heading">Demo hosts</h2>
            <span className="count">{String(hosts.length).padStart(2, "0")}</span>
          </div>
          <div className="host-list">
            {hosts.map((host) => (
              <button
                type="button" className="host" key={host.id}
                aria-label={host.name} aria-pressed={selected.id === host.id}
                ref={selected.id === host.id ? selectedHost : undefined}
                disabled={session.kind !== "idle"} onClick={() => selectHost(host)}
              >
                <span className="host-icon"><DisplayIcon /></span>
                <span className="host-copy"><strong>{host.name}</strong><small>{host.detail}</small></span>
                <span className={host.available ? "host-dot ready" : "host-dot"} aria-hidden="true" />
              </button>
            ))}
          </div>
          <p className="local-note">Devices are predefined. Discovery and pairing are not enabled.</p>
        </section>

        <section className="viewer" aria-labelledby="preview-heading">
          <div className={active ? "viewport active" : "viewport"} data-testid="preview">
            {active ? <PreviewArtwork /> : <div className="empty-grid" aria-hidden="true" />}
            <div className="viewport-tags">
              <span>CLIENT PREVIEW</span>
              <span>{tag}</span>
            </div>
            {!active && (
              <div className="empty-view">
                <span className="display"><DisplayIcon /></span>
                <h2 id="preview-heading">{error?.title ?? "No preview open"}</h2>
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
              <div>
                <span className={active ? "status active-status" : error ? "status error-status" : "status"} role="status">{status}</span>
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
                  {actionLabel}
                </button>
                {session.kind === "idle" && selected.available && (
                  <button type="button" className="action secondary" onClick={() => beginPreview(true)}>
                    Simulate timeout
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
                    Connection actions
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
      <p className="footnote"><span>PROTOTYPE / 01</span> Controls only. Native video, audio and input are separate.</p>
    </main>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("Missing application root");
createRoot(root).render(<StrictMode><App /></StrictMode>);
