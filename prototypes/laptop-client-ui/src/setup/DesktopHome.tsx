import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useSetup } from "./bridge";
import { Actions, Button, Heading, inputClasses, Measurements, Note, Screen } from "./Controls";
import {
  advice,
  displayName,
  durationLabels,
  readDesktop,
  type DesktopAction,
  type DesktopSession,
  type Display,
  type Duration,
  type Result,
} from "./desktop";
import type { Role } from "./live";

const idle = { kind: "idle" } as const;
const lost = { kind: "unknown" } as const;
const active = { kind: "active", stopping: false } as const;

type Props = {
  role: Role;
  adapter: number;
  changing: boolean;
  controls: ReactNode;
  motion: () => void;
  back: () => void;
};

function Landscape() {
  return (
    <>
      <rect width="112" height="62" rx="2" fill="#99f6e4" />
      <circle cx="78" cy="19" r="10" fill="#fef3c7" />
      <path fill="#0d9488" d="M0 49 32 15 55 38 68 29 112 56V62H0Z" />
      <path fill="#115e59" d="M0 40 20 38 43 50 86 31 112 48V62H0Z" />
    </>
  );
}

function Introduction({ host }: { host: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <div className="space-y-1">
        <Heading>{host ? "Share your desktop" : "Watch your gaming PC"}</Heading>
        <p>Private LAN · View only · No audio or remote input</p>
        <Note>Target 1080p60 · Balanced at 8 Mbps · GDI player</Note>
      </div>
      <svg aria-hidden="true" viewBox="0 0 196 96" className="hidden w-44 shrink-0 sm:block">
        <path d="M56 70h12v15H56zM39 85h46v4H39z" fill="#64748b" />
        <rect x="1" y="5" width="122" height="72" rx="6" fill="#334155" />
        <g transform="translate(6 10)">
          <Landscape />
        </g>
        <rect x="100" y="36" width="88" height="54" rx="6" fill="#334155" />
        <g transform="translate(105 41) scale(.7)">
          <Landscape />
        </g>
        <path d="M92 88h104l-6 6H98Z" fill="#64748b" />
      </svg>
    </div>
  );
}

function DurationPicker({ value, change }: { value: Duration; change: (duration: Duration) => void }) {
  return (
    <fieldset className="min-w-0">
      <legend className="mb-2 font-semibold">Choose the same duration on both devices</legend>
      <div className="grid gap-2 sm:grid-cols-2">
        {(["trial", "session"] as const).map((duration) => (
          <label
            key={duration}
            className="flex min-h-12 cursor-pointer items-center gap-3 rounded-xl border border-slate-300 bg-white px-4 py-2 font-semibold hover:border-teal-700 has-checked:border-teal-700 has-checked:bg-teal-50 has-checked:inset-ring has-checked:inset-ring-teal-700 dark:border-slate-700 dark:bg-slate-900 dark:hover:border-teal-300 dark:has-checked:border-teal-300 dark:has-checked:bg-teal-950 dark:has-checked:inset-ring-teal-300"
          >
            <input
              type="radio"
              name="duration"
              checked={value === duration}
              className={inputClasses}
              onChange={() => change(duration)}
            />
            {durationLabels[duration]}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

const endings = {
  cancelled: ["Stopped on this device", "Check the other device before starting again."],
  viewer: ["Player disconnected", "Check that the gaming PC stopped sharing."],
  cleanup: ["Cleanup unconfirmed", "Close Stream I/O. Verify both devices have stopped before reopening."],
  unavailable: ["Desktop unavailable", "Close Stream I/O and check the installed hardware kit."],
  busy: ["Device busy", "Finish other pairing or testing steps before starting."],
  list_failed: [
    "Couldn’t find displays",
    "Check the gaming PC’s adapter, displays and installed hardware kit.",
  ],
  idle: ["No desktop result available", "Check the other device and verify that sharing has stopped."],
} as const;

function DesktopResult({ result, back }: { result: Result; back: () => void }) {
  let summary;
  if (result.reason === "complete") {
    const rows: [string, string][] = [
      ["Pictures exchanged", String(result.pictures)],
      ["Skipped source ticks", String(result.skipped)],
      ["Local time including approval", `${(result.elapsedMs / 1000).toFixed(1)} s`],
    ];
    if (result.paints !== null) rows.push(["Distinct GDI paints", String(result.paints)]);
    summary = (
      <>
        <Heading>Desktop session complete</Heading>
        <Measurements rows={rows} />
        <Note>
          Compare picture and skip counts on both devices. A clean finish does not confirm streaming duration,
          physical display timing or sustained 60 fps.
        </Note>
      </>
    );
  } else {
    const [title, detail] =
      result.reason === "failed" || result.reason === "timeout"
        ? [
            result.reason === "failed" ? "Desktop session interrupted" : "Desktop session timed out",
            advice[result.stage],
          ]
        : endings[result.reason];
    summary = (
      <>
        <Heading>{title}</Heading>
        <p>{detail}</p>
      </>
    );
  }
  return (
    <>
      {summary}
      <p>Check that capture, the player and the gaming PC’s listener have stopped.</p>
      {result.reason !== "cleanup" && result.reason !== "unavailable" && (
        <Actions align="end">
          <Button onClick={back}>Back to home</Button>
        </Actions>
      )}
    </>
  );
}

export function Desktop({ role, adapter, changing, controls, motion, back }: Props) {
  const host = role === "host";
  const [duration, setDuration] = useState<Duration>("trial");
  const [source, setSource] = useState<{ display: Display; index: number }>();
  const listing = host && !source;
  const read = useCallback(
    (reply: unknown, action: DesktopAction) =>
      readDesktop(reply, action, role, duration, listing || action === "desktop_list"),
    [role, duration, listing],
  );
  const { session, request } = useSetup<DesktopAction, DesktopSession>({
    status: "desktop_status",
    stop: "desktop_stop",
    read,
    lost,
    idle,
  });
  const displays = session.kind === "listed" ? session.displays : undefined;
  const stopping = session.kind === "active" && session.stopping;
  const main = useRef<HTMLElement>(null);
  const displayMenu = useRef<HTMLSelectElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    window.scrollTo(0, 0);
    (displayMenu.current ?? (stopping ? null : stop.current) ?? main.current)?.focus();
  }, [session.kind, stopping]);

  function findDisplays() {
    setSource(undefined);
    void request("desktop_list", active);
  }

  if (session.kind === "idle" || session.kind === "listed") {
    return (
      <Screen ref={main} compact>
        <Introduction host={host} />
        {controls}
        <fieldset className="min-w-0 space-y-3" disabled={changing}>
          {host && (
            <div className="flex flex-col gap-3 sm:flex-row sm:items-center">
              {displays?.length ? (
                <label className="flex min-w-0 flex-1 flex-col gap-2 font-semibold sm:flex-row sm:items-center sm:gap-3">
                  Display
                  <select
                    className="min-h-12 min-w-0 rounded-xl border border-slate-500 bg-white px-3 text-sm focus-visible:outline-2 focus-visible:outline-offset-2 sm:flex-1 sm:text-base dark:bg-slate-900"
                    ref={displayMenu}
                    value={source?.index ?? ""}
                    onChange={(event) => {
                      const index = event.target.selectedIndex - 1;
                      const display = displays[index];
                      setSource(display ? { display, index } : undefined);
                    }}
                  >
                    <option value="">Choose a display</option>
                    {displays.map((display, index) => (
                      <option key={display.number} value={index}>
                        {displayName(display)}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                <div role="status" className="flex-1">
                  {displays
                    ? "No supported displays found. Check the NVIDIA adapter and 8-bit SDR display mode (1080p or 1440p)."
                    : "Find available displays on this adapter. This does not capture your screen."}
                </div>
              )}
              <Button variant={displays?.length ? "secondary" : "primary"} onClick={findDisplays}>
                {displays ? "Refresh displays" : "Find displays"}
              </Button>
            </div>
          )}
          <DurationPicker value={duration} change={setDuration} />
          <p id="desktop-permission">
            {host ? (
              <>
                <strong>Your entire display will be visible, including notifications.</strong> Hide private
                content. Approve here first, then on the laptop within 60 seconds. Confirm the exact display
                in the second prompt on this PC.
              </>
            ) : (
              <>
                <strong>Start on the gaming PC first.</strong> Approve here within 60 seconds of PC approval.
                The PC owner must confirm the display before you can view it. Keep this screen private.
              </>
            )}{" "}
            Stay present throughout.
          </p>
          <Actions align="end">
            <Button variant="secondary" aria-describedby="pattern" onClick={motion}>
              Motion test
            </Button>
            <span id="pattern" className="text-sm sm:mr-auto">
              Generated pattern only
            </span>
            <Button
              disabled={listing}
              aria-describedby="desktop-permission"
              onClick={(event) => {
                if (event.detail <= 1 && !listing)
                  void request(`desktop_${duration}_${source?.index ?? 0}`, active);
              }}
            >
              {host ? "Share desktop" : "Watch desktop"}
            </Button>
          </Actions>
        </fieldset>
      </Screen>
    );
  }

  const unknown = session.kind === "unknown";
  return (
    <Screen ref={main}>
      <p className="font-semibold text-teal-700 dark:text-teal-300">
        Adapter {adapter}
        {source && ` · ${displayName(source.display)}`}
        {!listing && ` · ${durationLabels[duration]}`}
      </p>
      {session.kind === "ended" ? (
        <DesktopResult result={session.result} back={back} />
      ) : (
        <>
          <div role={unknown ? "alert" : "status"}>
            <Heading>
              {unknown
                ? "Desktop status unavailable"
                : stopping
                  ? "Stopping"
                  : listing
                    ? "Finding displays"
                    : "Desktop session in progress"}
            </Heading>
          </div>
          <Actions align="end">
            {unknown && (
              <Button variant="secondary" onClick={() => void request("desktop_status")}>
                Check status
              </Button>
            )}
            <Button
              ref={stop}
              disabled={stopping}
              onClick={() => void request("desktop_stop", { kind: "active", stopping: true })}
            >
              {stopping ? "Stopping…" : "Stop"}
            </Button>
          </Actions>
          {unknown || stopping ? (
            <p>
              Decline open prompts. Check both devices and verify that capture, the player and the listener
              have stopped.
            </p>
          ) : listing ? (
            <p>Checking display information only. Capture stays off.</p>
          ) : (
            <>
              <p>
                Check the separate Windows prompt. Verify the paired device, program and duration before
                approving.
                {host
                  ? " Start on the laptop within 60 seconds of approval here. Then confirm the exact display in the capture window within 30 seconds."
                  : " Wait for the PC owner to confirm the display. Video opens in a separate player."}
              </p>
              <p>
                Stay present. Stop if private content may appear.{" "}
                {host ? "Keep the Stop sharing control visible." : "You can also disconnect in the player."}
              </p>
            </>
          )}
          <Note>Closing this window also requests Stop.</Note>
        </>
      )}
    </Screen>
  );
}
