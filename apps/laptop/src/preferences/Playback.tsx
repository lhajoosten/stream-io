import { useRef, useState } from "react";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { Actions } from "../ui/Actions";
import { Setting, QualityRequest, fixture } from "./Setting";
import { ResetPreferences } from "./ResetPreferences";
import { canSaveWorking, supported, target, type Preferences } from "./usePreferences";

function PlaybackWarning({ children }: { children: React.ReactNode }) {
  return (
    <p
      role="alert"
      className="flex items-start gap-2.5 rounded-lg border border-rim bg-surface p-3 text-muted forced-colors:border-[CanvasText]"
    >
      <span className="mt-0.5 flex-none text-accent">
        <Icon name="warning" />
      </span>
      {children}
    </p>
  );
}

export function StorageWarning() {
  return (
    <PlaybackWarning>
      Playback preferences may only last until you leave. Earlier choices or safe defaults may return on
      restart.
    </PlaybackWarning>
  );
}

const compactButton = "min-h-11! px-3! py-2!";
const sessionButton = `${compactButton} max-[521px]:w-full aria-disabled:cursor-default aria-disabled:border-rim! aria-disabled:bg-selected!`;
const overlayFocus =
  "focus-visible:outline-2! focus-visible:outline-white! focus-visible:-outline-offset-2! forced-colors:focus-visible:outline-3! forced-colors:focus-visible:outline-[Highlight]! forced-colors:focus-visible:-outline-offset-3!";
const overlayButton = `${overlayFocus} pointer-events-auto flex min-h-(--control) min-w-(--control) shrink-0 items-center justify-center rounded-full text-sm text-white! enabled:hover:bg-white/22 focus-visible:bg-white/22 forced-colors:outline forced-colors:outline-[ButtonText] forced-colors:-outline-offset-3`;
type VolumeProps = { prefs: Preferences; compact?: boolean };

export function VolumeSlider({ prefs, compact = false }: VolumeProps) {
  const { volume } = prefs;
  return (
    <label
      className={`flex min-w-0 items-center gap-1.5 ${compact ? "w-36.5 text-[13px] @max-[631px]:hidden" : "flex-1"}`}
    >
      <span className="sr-only">Playback volume</span>
      <input
        type="range"
        className={`min-h-11 w-0 flex-1 cursor-pointer ${compact ? `rounded-lg ${overlayFocus}` : "focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus"}`}
        min="0"
        max="100"
        value={volume}
        aria-valuetext={`${volume}%`}
        onChange={(event) => prefs.setVolume(event.target.valueAsNumber)}
      />
      <span className="min-w-[4ch] text-right tabular-nums" aria-hidden="true">
        {volume}%
      </span>
    </label>
  );
}

export function LocalVolume({ prefs, compact = false }: VolumeProps) {
  const { muted } = prefs;
  return (
    <div
      className={`pref-volume flex items-center ${compact ? "pointer-events-auto flex-none accent-white" : "w-full max-w-120 flex-[1_1_285px] gap-3 max-[521px]:gap-2"}`}
    >
      <Button
        variant={compact ? "quiet" : "secondary"}
        className={compact ? overlayButton : `${compactButton} w-auto! max-[521px]:px-2!`}
        onClick={() => prefs.setMuted(!muted)}
        title={compact ? (muted ? "Unmute" : "Mute") : undefined}
        leading={
          <svg
            className={compact ? "size-5.5" : "size-4"}
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <path d="M3 9h4l5-4v14l-5-4H3Z" />
            <path d={muted ? "m16 10 5 5m0-5-5 5" : "M16 9a5 5 0 0 1 0 6M19 6a9 9 0 0 1 0 12"} />
          </svg>
        }
      >
        <span className={compact ? "sr-only" : undefined}>{muted ? "Unmute" : "Mute"}</span>
      </Button>
      <VolumeSlider prefs={prefs} compact={compact} />
    </div>
  );
}

const outputs = ["Headphones", "Laptop speakers"] as const;
type Output = (typeof outputs)[number];
type Route =
  | { state: "waiting" }
  | { state: "active"; output: Output }
  | { state: "removed"; output: Output }
  | { state: "failed"; output: Output };

function routeStatus(route: Route) {
  switch (route.state) {
    case "waiting":
      return "Choose an output";
    case "active":
      return route.output;
    case "removed":
      return `${route.output} disconnected`;
    case "failed":
      return "Playback failed";
  }
}

// Route state belongs only to this mounted player. No output opens on start,
// removal or replacement. The player can unmount mid-selection without cleanup.
function PlaybackRoute({
  prefs,
  route,
  setRoute,
  disconnected,
  setDisconnected,
}: {
  prefs: Preferences;
  route: Route;
  setRoute: (route: Route) => void;
  disconnected: Output[];
  setDisconnected: (outputs: Output[]) => void;
}) {
  const selectedButton = useRef<HTMLButtonElement>(null);

  function choose(output: Output) {
    if (route.state === "active" && route.output === output) return;
    if (disconnected.includes(output)) {
      setDisconnected(disconnected.filter((item) => item !== output));
      if (route.state === "removed" && route.output === output) setRoute({ state: "waiting" });
    } else {
      setRoute({ state: "active", output });
    }
  }

  return (
    <Setting label="Simulated audio output">
      <p className="text-muted">
        {route.state === "removed" && "Sound paused. Video continues. Reconnect or choose another output. "}
        {route.state === "failed" &&
          `Sound paused. Video continues. Retry ${route.output} or switch outputs. `}
        {route.state === "waiting" && "Pick an output for this session. "}
        {prefs.muted ? "Mute stays on when switching." : "Your volume stays the same when switching."}
      </p>
      <Actions>
        {outputs.map((output) => {
          const selected = route.state !== "waiting" && route.output === output;
          const missing = disconnected.includes(output);
          const retry = selected && route.state === "failed";
          return (
            <Button
              variant="secondary"
              className={sessionButton}
              key={output}
              ref={selected ? selectedButton : null}
              aria-disabled={selected && route.state === "active"}
              onClick={() => choose(output)}
            >
              {missing ? "Reconnect" : retry ? "Retry" : selected ? "Using" : "Use"} {output}
            </Button>
          );
        })}
      </Actions>
      {route.state === "active" && (
        <Actions className={`${fixture} mt-1.5`}>
          <span>Simulate</span>
          <Button
            variant="secondary"
            className={sessionButton}
            onClick={() => {
              selectedButton.current?.focus();
              setDisconnected([...disconnected, route.output]);
              setRoute({ ...route, state: "removed" });
            }}
          >
            Remove output
          </Button>
          <Button
            variant="secondary"
            className={sessionButton}
            onClick={() => {
              selectedButton.current?.focus();
              setRoute({ ...route, state: "failed" });
            }}
          >
            Playback failure
          </Button>
        </Actions>
      )}
    </Setting>
  );
}

// Keep the simulated route and preset alive while either view hides its controls.
export function usePlaybackOptions(prefs: Preferences, audioAllowed: boolean) {
  const [route, setRoute] = useState<Route>({ state: "waiting" });
  const [disconnected, setDisconnected] = useState<Output[]>([]);
  const [quality] = useState(prefs.quality);
  const accepted = supported(quality, prefs.limited);
  const pending = quality !== prefs.quality;
  const saved = quality === prefs.working;

  const audioStatus = audioAllowed
    ? `${routeStatus(route)} · ${prefs.muted ? "Muted locally" : "Unmuted"}`
    : "Host audio off";
  const warnings = (
    <>
      {prefs.storageError && <StorageWarning />}
      {!accepted && (
        <PlaybackWarning>
          {quality} exceeds the simulated 8 Mb/s limit. No preset applied.{" "}
          {pending
            ? `${prefs.quality} will be requested next session.`
            : `After disconnecting, confirm ${prefs.working && supported(prefs.working, prefs.limited) ? prefs.working : "Balanced"} or another preset in Streaming.`}
        </PlaybackWarning>
      )}
    </>
  );
  const settings = (
    <div className="grid gap-4">
      {audioAllowed ? (
        <PlaybackRoute
          prefs={prefs}
          route={route}
          setRoute={setRoute}
          disconnected={disconnected}
          setDisconnected={setDisconnected}
        />
      ) : (
        <p className="text-muted">
          To test output switching, allow audio on the gaming PC at the next connection. No sound is sent.
        </p>
      )}
      <QualityRequest quality={quality} variant="session">
        {pending && (
          <Setting label={`Next session · ${prefs.quality} · ${target(prefs.quality)}`}>
            <p className="text-muted">Try this preset before saving it as working.</p>
          </Setting>
        )}
        {canSaveWorking(quality, prefs.quality, prefs.limited) && (
          <Actions>
            <Button
              variant="secondary"
              className={sessionButton}
              onClick={() => {
                if (!saved) prefs.saveWorking(quality);
              }}
              aria-disabled={saved}
              leading={saved && <Icon name="check" />}
            >
              {saved ? (prefs.storageError ? "Kept for now" : "Saved for this pair") : "Save as working"}
            </Button>
            <span className="text-[13px] text-muted">
              For this simulated pair only. Hardware support is unknown.
            </span>
          </Actions>
        )}
      </QualityRequest>
      <ResetPreferences variant="session" prefs={prefs} current={quality} />
    </div>
  );
  return { audioStatus, quality, warnings, settings };
}
