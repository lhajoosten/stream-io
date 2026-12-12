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

const practiceButton =
  "flex min-h-11 items-center gap-2.5 rounded-lg p-2 text-sm/[normal] font-semibold enabled:hover:bg-surface enabled:hover:text-foreground disabled:opacity-60 " +
  "max-[871px]:text-[13px] max-[721px]:min-h-9.5 max-[721px]:py-0 max-[361px]:gap-1.5 max-[361px]:px-1";
const practiceIcon = "size-4.5 min-[721px]:max-[871px]:hidden max-[721px]:w-4";

function DemoHeader({ onOpen, returning, phase }: DemoProps & { phase: Session["kind"] }) {
  return (
    <header className="topbar flex min-h-20 items-center gap-5 border-b border-line max-[871px]:gap-2.5 max-[781px]:min-h-16 max-[721px]:flex-wrap max-[721px]:gap-y-0 max-[721px]:pt-2 max-[521px]:gap-x-1.5">
      <a className="no-underline" href="./" aria-label="Stream I/O demo home">
        <Brand />
      </a>
      <span className="flex items-center gap-2 border-l border-line pl-5 text-sm/[normal] font-medium text-muted max-[1101px]:hidden">
        <Icon name="laptop" /> Laptop client
      </span>
      <span className="ml-auto flex items-center gap-2 text-sm/[normal] font-medium text-muted max-[781px]:gap-1.5 max-[781px]:text-xs/[normal]">
        <Icon name="offline" className="size-4.5 max-[361px]:hidden" /> Offline demo
      </span>
      <nav
        className="flex items-center gap-2.5 max-[871px]:gap-1 max-[721px]:order-2 max-[721px]:w-full"
        aria-label="Local simulations"
      >
        <Button
          variant="link"
          className={practiceButton}
          autoFocus={returning}
          disabled={phase !== "idle"}
          onClick={() => onOpen("laptop")}
        >
          <Icon name="laptop" className={practiceIcon} /> Everyday play
        </Button>
        <Button
          variant="quiet"
          className={practiceButton}
          disabled={phase !== "idle"}
          onClick={() => onOpen("host")}
        >
          <Icon name="monitor" className={practiceIcon} /> Host center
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

const hostButton =
  "group flex min-w-0 items-center gap-3.5 rounded-[14px] border border-transparent bg-surface p-4 text-left " +
  "max-[1121px]:gap-2.5 max-[1121px]:px-2.5 max-[1121px]:py-3.25 max-[781px]:gap-3 max-[781px]:rounded-[10px] max-[781px]:py-2 " +
  "enabled:not-aria-pressed:hover:border-muted aria-pressed:border-rim aria-pressed:bg-selected " +
  "forced-colors:border-[ButtonText] forced-colors:aria-pressed:outline-2 forced-colors:aria-pressed:outline-[Highlight]";

function HostPicker({ selected, disabled, selectedRef, onSelect }: HostPickerProps) {
  return (
    <Panel
      className="flex flex-col p-[clamp(16px,1.8vw,26px)] max-[781px]:rounded-[14px] max-[781px]:px-3 max-[781px]:py-2.5"
      aria-labelledby="hosts-heading"
      header={
        <header className="flex items-center justify-between gap-2 px-0.5 pt-0.5 pb-4 max-[781px]:pb-2.5">
          <h2
            className="text-lg/[normal] font-[650] tracking-tight max-[781px]:text-base/[normal]"
            id="hosts-heading"
          >
            Demo hosts
          </h2>
          <span className="text-[13px] text-muted">
            {hosts.filter((host) => host.available).length} available
          </span>
        </header>
      }
      footer={
        <p className="mx-1 mt-5 flex items-start gap-2.5 text-[13px] leading-[1.55] text-muted max-[781px]:hidden">
          <Icon name="info" className="mt-0.5 size-4" /> Demo hosts are fictional. No real device is
          contacted.
        </p>
      }
    >
      <div className="grid flex-1 auto-rows-fr gap-3 max-[781px]:gap-2">
        {hosts.map((host) => (
          <button
            type="button"
            className={hostButton}
            key={host.id}
            aria-label={host.name}
            aria-describedby={host.id}
            aria-pressed={selected.id === host.id}
            ref={selected.id === host.id ? selectedRef : undefined}
            disabled={disabled}
            onClick={() => onSelect(host)}
          >
            <span className="grid size-11 flex-none place-items-center rounded-[10px] bg-panel text-muted group-aria-pressed:bg-[color-mix(in_srgb,var(--accent)_12%,var(--selected))] group-aria-pressed:text-accent max-[1121px]:h-9 max-[1121px]:w-8.5">
              <Icon name="monitor" className="size-5.75 max-[1121px]:size-5" />
            </span>
            <span>
              <strong className="text-[15px] font-[640] tracking-[-.015em] max-[1121px]:text-sm/[normal]">
                {host.name}
              </strong>
              <small
                id={host.id}
                className="mt-1.25 flex items-center gap-1.75 text-[13px] text-muted max-[781px]:mt-0.5 max-[781px]:text-xs/[normal]"
              >
                <span
                  className={`size-2 rounded-full ${host.available ? "bg-available" : "border-[1.5px] border-muted"}`}
                  aria-hidden="true"
                />
                {host.available ? "Available" : "Offline"}
              </small>
            </span>
            {selected.id === host.id && (
              <span className="ml-auto grid size-5 flex-none place-items-center rounded-full bg-accent text-on-accent">
                <Icon name="check" className="size-3.5 stroke-3 forced-colors:stroke-[ButtonText]" />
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
      <section
        className="pt-[clamp(28px,5dvh,60px)] pb-7 max-[781px]:py-5 max-[721px]:py-3.5"
        aria-labelledby="heading"
      >
        <h1
          id="heading"
          className="text-[clamp(30px,3.2vw,42px)] leading-[1.16] font-[680] tracking-[-.045em]"
        >
          Connect to a host
        </h1>
        <p className="mt-2.25 leading-normal text-muted max-[781px]:mt-1.25 max-[781px]:text-sm/normal max-[721px]:hidden">
          Select a demo device for a local preview.
        </p>
      </section>
      <PanelPair className="workspace gap-6 max-[1121px]:gap-4.5 max-[781px]:grid-cols-1 max-[781px]:gap-3.5">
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
