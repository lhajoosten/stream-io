import { useRef, useState } from "react";
import { Icon } from "../Icon";
import { supported, target, type Preferences } from "./usePreferences";

export function StorageWarning() {
  return (
    <p role="alert" className="pref-warning">
      <Icon name="warning" />
      Playback preferences may only last until you leave. Earlier choices or safe defaults may return on restart.
    </p>
  );
}

export function LocalVolume({ prefs }: { prefs: Preferences }) {
  const { muted, volume } = prefs;
  return (
    <div className="pref-volume">
      <button type="button" className="action secondary" onClick={() => prefs.setMuted(!muted)}>
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor"
          strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M3 9h4l5-4v14l-5-4H3Z" />
          <path d={muted ? "m16 10 5 5m0-5-5 5" : "M16 9a5 5 0 0 1 0 6M19 6a9 9 0 0 1 0 12"} />
        </svg>
        {muted ? "Unmute" : "Mute"}
      </button>
      <label>
        <span className="sr-only">Playback volume</span>
        <input type="range" min="0" max="100" value={volume} aria-valuetext={`${volume}%`}
          onChange={(event) => prefs.setVolume(event.target.valueAsNumber)} />
        <span aria-hidden="true">{volume}%</span>
      </label>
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
    case "waiting": return "Choose an output";
    case "active": return route.output;
    case "removed": return `${route.output} disconnected`;
    case "failed": return "Playback failed";
  }
}

// Route state belongs only to this mounted player. No output opens on start,
// removal or replacement. The player can unmount mid-selection without cleanup.
function PlaybackRoute({ prefs, route, setRoute, disconnected, setDisconnected }: {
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
    <div className="pref-section">
      <strong>Simulated audio output</strong>
      <p>
        {route.state === "removed" && "Sound paused. Video continues. Reconnect or choose another output. "}
        {route.state === "failed" && `Sound paused. Video continues. Retry ${route.output} or switch outputs. `}
        {route.state === "waiting" && "Pick an output for this session. "}
        {prefs.muted ? "Mute stays on when switching." : "Your volume stays the same when switching."}
      </p>
      <div className="pref-actions">
        {outputs.map((output) => {
          const selected = route.state !== "waiting" && route.output === output;
          const missing = disconnected.includes(output);
          const retry = selected && route.state === "failed";
          return (
            <button type="button" className="action secondary" key={output}
              ref={selected ? selectedButton : null} aria-disabled={selected && route.state === "active"}
              onClick={() => choose(output)}>
              {missing ? "Reconnect" : retry ? "Retry" : selected ? "Using" : "Use"} {output}
            </button>
          );
        })}
      </div>
      {route.state === "active" && (
        <div className="pref-fixture">
          <span>Simulate</span>
          <button type="button" className="action secondary"
            onClick={() => {
              selectedButton.current?.focus();
              setDisconnected([...disconnected, route.output]);
              setRoute({ ...route, state: "removed" });
            }}>Remove output</button>
          <button type="button" className="action secondary"
            onClick={() => {
              selectedButton.current?.focus();
              setRoute({ ...route, state: "failed" });
            }}>Playback failure</button>
        </div>
      )}
    </div>
  );
}

export function PlaybackOptions({ prefs, audioAllowed, onOpenChange }: {
  prefs: Preferences;
  audioAllowed: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  const [route, setRoute] = useState<Route>({ state: "waiting" });
  const [disconnected, setDisconnected] = useState<Output[]>([]);
  const [open, setOpen] = useState(false);
  const [quality] = useState(prefs.quality);
  const accepted = supported(quality, prefs.limited);
  const saved = quality === prefs.working;

  return (
    <div className="pref-session">
      <div className="pref-audio-bar">
        {audioAllowed && <LocalVolume prefs={prefs} />}
        <p role="status">{audioAllowed
          ? `${routeStatus(route)} · ${prefs.muted ? "Muted locally" : "Unmuted"}`
          : "Host audio off"}</p>
        <button type="button" className="action secondary" aria-expanded={open}
          onClick={() => { setOpen(!open); onOpenChange?.(!open); }}>
          Session settings <Icon name="down" />
        </button>
      </div>
      {prefs.storageError && <StorageWarning />}
      {!accepted && (
        <p className="pref-warning" role="alert">
          <Icon name="warning" />
          {quality} exceeds the simulated 8 Mb/s limit. No preset applied. After disconnecting,
          confirm {prefs.working && supported(prefs.working, prefs.limited) ? prefs.working : "Balanced"} or another preset in Streaming.
        </p>
      )}
      {open && (
        <div className="pref-session-body">
          {audioAllowed
            ? <PlaybackRoute prefs={prefs} route={route} setRoute={setRoute}
                disconnected={disconnected} setDisconnected={setDisconnected} />
            : <p>To test output switching, allow audio on the gaming PC at the next connection. No sound is sent.</p>}
          <div className="pref-section">
            <strong>Requested · {quality} · {target(quality)}</strong>
            <p>Actual resolution, frame rate and bitrate unavailable in this simulation.</p>
            {accepted && (
              <div className="pref-actions">
                <button type="button" className="action secondary" onClick={() => { if (!saved) prefs.saveWorking(); }} aria-disabled={saved}>
                  {saved ? <><Icon name="check" /> {prefs.storageError ? "Kept for now" : "Saved for this pair"}</> : "Save as working"}
                </button>
                <span>For this simulated pair only. Hardware support is unknown.</span>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
