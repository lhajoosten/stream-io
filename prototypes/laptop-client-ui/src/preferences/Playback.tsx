import { useRef, useState } from "react";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { Actions } from "../ui/Actions";
import { Setting, QualityRequest } from "./Setting";
import { ResetPreferences } from "./ResetPreferences";
import { canSaveWorking, supported, target, type Preferences } from "./usePreferences";

function PlaybackWarning({ children }: { children: React.ReactNode }) {
  return (
    <p
      role="alert"
      className="pref-warning flex items-start gap-2.5 rounded-[10px] border border-solid border-rim bg-surface p-3"
    >
      <Icon name="warning" />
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

export function VolumeSlider({ prefs }: { prefs: Preferences }) {
  const { volume } = prefs;
  return (
    <label className="flex min-w-0 flex-1 items-center gap-1.5">
      <span className="sr-only">Playback volume</span>
      <input
        type="range"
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

export function LocalVolume({ prefs, compact = false }: { prefs: Preferences; compact?: boolean }) {
  const { muted } = prefs;
  return (
    <div className="pref-volume flex w-full max-w-[480px] flex-[1_1_285px] items-center gap-3">
      <Button
        variant="secondary"
        onClick={() => prefs.setMuted(!muted)}
        title={compact ? (muted ? "Unmute" : "Mute") : undefined}
        leading={
          <svg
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
      <VolumeSlider prefs={prefs} />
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
      <p>
        {route.state === "removed" && "Sound paused. Video continues. Reconnect or choose another output. "}
        {route.state === "failed" &&
          `Sound paused. Video continues. Retry ${route.output} or switch outputs. `}
        {route.state === "waiting" && "Pick an output for this session. "}
        {prefs.muted ? "Mute stays on when switching." : "Your volume stays the same when switching."}
      </p>
      <Actions className="pref-actions">
        {outputs.map((output) => {
          const selected = route.state !== "waiting" && route.output === output;
          const missing = disconnected.includes(output);
          const retry = selected && route.state === "failed";
          return (
            <Button
              variant="secondary"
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
        <Actions className="pref-fixture mt-1.5">
          <span>Simulate</span>
          <Button
            variant="secondary"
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
        <p>
          To test output switching, allow audio on the gaming PC at the next connection. No sound is sent.
        </p>
      )}
      <QualityRequest quality={quality} variant="session">
        {pending && (
          <Setting label={`Next session · ${prefs.quality} · ${target(prefs.quality)}`}>
            <p>Try this preset before saving it as working.</p>
          </Setting>
        )}
        {canSaveWorking(quality, prefs.quality, prefs.limited) && (
          <Actions className="pref-actions">
            <Button
              variant="secondary"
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
