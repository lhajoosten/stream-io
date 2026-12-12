import type { Ref } from "react";
import type { Role } from "../everyday";
import { Icon } from "../Icon";
import { ThemePicker } from "../ThemePicker";
import { Button } from "../ui/Button";
import { Panel, PanelPair } from "../ui/Panel";
import { Brand, Screen } from "../ui/Screen";
import { hosts, type Host, type Session } from "./session";
import { useDemoSession } from "./useDemoSession";
import { Viewer } from "./Viewer";

type DemoProps = {
  onOpen: (role: Role) => void;
  returning: boolean;
};

function DemoHeader({ onOpen, returning, phase }: DemoProps & { phase: Session["kind"] }) {
  return (
    <header className="topbar demo-bar">
      <a className="no-underline" href="./" aria-label="Stream I/O demo home">
        <Brand />
      </a>
      <span className="client">
        <Icon name="laptop" /> Laptop client
      </span>
      <span className="mode">
        <Icon name="offline" /> Offline demo
      </span>
      <nav className="practice-entry" aria-label="Local simulations">
        <Button
          variant="link"
          autoFocus={returning}
          disabled={phase !== "idle"}
          onClick={() => onOpen("laptop")}
        >
          <Icon name="laptop" /> Everyday play
        </Button>
        <Button variant="quiet" disabled={phase !== "idle"} onClick={() => onOpen("host")}>
          <Icon name="monitor" /> Host center
        </Button>
      </nav>
      {/* Keep the pending keyboard path between Cancel and Home. */}
      <ThemePicker disabled={phase === "pending"} />
    </header>
  );
}

type HostPickerProps = {
  selected: Host;
  disabled: boolean;
  selectedRef: Ref<HTMLButtonElement>;
  onSelect: (host: Host) => void;
};

function HostPicker({ selected, disabled, selectedRef, onSelect }: HostPickerProps) {
  return (
    <Panel
      className="hosts flex flex-col"
      aria-labelledby="hosts-heading"
      header={
        <header className="hosts-head flex items-center justify-between gap-2">
          <h2 id="hosts-heading">Demo hosts</h2>
          <span className="text-[13px] text-muted">
            {hosts.filter((host) => host.available).length} available
          </span>
        </header>
      }
      footer={
        <p className="local-note mx-1 mt-5 flex items-start gap-2.5 text-[13px] leading-[1.55] text-muted">
          <Icon name="info" /> Demo hosts are fictional. No real device is contacted.
        </p>
      }
    >
      <div className="host-list grid flex-1 auto-rows-fr gap-3">
        {hosts.map((host) => (
          <button
            type="button"
            className="host flex min-w-0 items-center text-left"
            key={host.id}
            aria-label={host.name}
            aria-describedby={host.id}
            aria-pressed={selected.id === host.id}
            ref={selected.id === host.id ? selectedRef : undefined}
            disabled={disabled}
            onClick={() => onSelect(host)}
          >
            <span className="host-icon">
              <Icon name="monitor" />
            </span>
            <span className="host-copy">
              <strong>{host.name}</strong>
              <small id={host.id} className="mt-[5px] flex items-center gap-[7px] text-[13px] text-muted">
                <span className={host.available ? "host-dot ready" : "host-dot"} aria-hidden="true" />
                {host.available ? "Available" : "Offline"}
              </small>
            </span>
            {selected.id === host.id && (
              <span className="selected">
                <Icon name="check" />
              </span>
            )}
          </button>
        ))}
      </div>
    </Panel>
  );
}

export function Demo({ onOpen, returning }: DemoProps) {
  const { session, send, action, selectedHost } = useDemoSession();
  return (
    <Screen
      header={<DemoHeader onOpen={onOpen} returning={returning} phase={session.kind} />}
      onMouseDownCapture={(event) => {
        // A second press may land outside the footer when actions collapse.
        if (event.detail > 1 && document.activeElement === action.current) event.preventDefault();
      }}
    >
      <section className="intro demo-intro" aria-labelledby="heading">
        <h1 id="heading">Connect to a host</h1>
        <p>Select a demo device for a local preview.</p>
      </section>
      <PanelPair className="workspace gap-6">
        <HostPicker
          selected={session.host}
          disabled={session.kind !== "idle"}
          selectedRef={selectedHost}
          onSelect={(host) => send({ type: "select", host })}
        />
        <Viewer session={session} send={send} action={action} />
      </PanelPair>
    </Screen>
  );
}
