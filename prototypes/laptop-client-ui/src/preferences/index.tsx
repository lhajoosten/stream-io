import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../Icon";
import { LocalVolume, StorageWarning } from "./Playback";
import { choices, profiles, supported, target, type Preferences, type Quality, type Role } from "./usePreferences";
import "./preferences.css";

export { PlaybackOptions } from "./Playback";
export { usePreferences, forgetPlaybackPreferences, type Preferences } from "./usePreferences";

export type AccountTab = "Account" | "Security";
export const AccountSections = createContext<{
  flow: ReactNode;
  initial: AccountTab;
  content: (tab: AccountTab, change: (tab: AccountTab) => void) => ReactNode;
} | null>(null);

const sections = {
  Account: "M8 8a4 4 0 1 1 8 0 4 4 0 0 1-8 0ZM4 21a8 8 0 0 1 16 0",
  Security: "M12 2 3 6v6q0 7 9 10 9-3 9-10V6ZM8 12l3 3 5-6",
  General: "M3 7h3m5 0h10M6 4h5v6H6ZM3 17h10m5 0h3m-8-3h5v6h-5Z",
  Streaming: "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2Zm6 4v8l6-4Z",
  Audio: "M3 9h4l5-4v14l-5-4H3ZM16 9a5 5 0 0 1 0 6M19 6a9 9 0 0 1 0 12",
  Input: "M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2Zm2 4h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M6 12h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M9 15h6",
  Appearance: "M12 2a10 10 0 0 0 0 20q4 0 2-4t4-4q5 0 3-6t-9-6ZM6 12h.5M9 7h.5M15 7h.5",
  Devices: "M8 16H4q-2 0-2-2V5q0-2 2-2h13q2 0 2 2v2M5 20h5m-2-4v4m5-10h9v11h-9Zm4 8h1",
  Diagnostics: "M2 12h5l4-9 4 18 3-9h4",
};
type Section = keyof typeof sections;
const all = Object.keys(sections) as Section[];
const local = all.filter((name) => name !== "Account" && name !== "Security");

function Navigation({ section, change }: { section: Section; change: (name: Section) => void }) {
  const names: Section[] = useContext(AccountSections) ? all : local;
  return (
    <>
      <div role="tablist" aria-label="Preferences" aria-orientation="vertical" className="pref-tabs"
        onKeyDown={(event) => {
          const index = names.indexOf(section);
          const next = {
            ArrowDown: (index + 1) % names.length,
            ArrowUp: (index + names.length - 1) % names.length,
            Home: 0,
            End: names.length - 1,
          }[event.key];
          if (next === undefined) return;
          event.preventDefault();
          event.currentTarget.querySelectorAll<HTMLButtonElement>("button")[next]?.focus();
          change(names[next]!);
        }}>
        {names.map((name) => (
          <button type="button" key={name} id={`pref-${name}`} role="tab" aria-controls="pref-body"
            aria-selected={section === name} tabIndex={section === name ? 0 : -1}
            onClick={() => change(name)}>
            <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor"
              strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">
              <path d={sections[name]} />
            </svg>
            {name}
          </button>
        ))}
      </div>
      <select aria-label="Preferences section" className="pref-select"
        value={section} onChange={(event) => change(event.target.value as Section)}>
        {names === all ? (
          <>
            <optgroup label="Profile">
              <option>Account</option>
              <option>Security</option>
            </optgroup>
            <optgroup label="This device">
              {local.map((name) => <option key={name}>{name}</option>)}
            </optgroup>
          </>
        ) : local.map((name) => <option key={name}>{name}</option>)}
      </select>
    </>
  );
}

function Confirm({ title, children, confirm, onConfirm, onClose }: {
  title: string; children: ReactNode; confirm: string; onConfirm: () => void; onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { ref.current?.showModal(); }, []);
  return (
    <dialog ref={ref} aria-labelledby="pref-confirm-title" aria-describedby="pref-confirm-copy" onClose={onClose}>
      <h2 id="pref-confirm-title">{title}</h2>
      <div id="pref-confirm-copy">{children}</div>
      <div className="pref-actions">
        <button type="button" className="action secondary" onClick={() => ref.current?.close()}>Cancel</button>
        <button type="button" className="action" onClick={() => { ref.current?.close(); onConfirm(); }}>
          {confirm}
        </button>
      </div>
    </dialog>
  );
}

function QualitySettings({ prefs, paired }: { prefs: Preferences; paired: boolean }) {
  const [confirm, setConfirm] = useState<Quality>();
  const radios = useRef<HTMLFieldSetElement>(null);
  const { quality, working, limited } = prefs;
  const rejected = !supported(quality, limited);
  const restorable = working && supported(working, limited);
  const fallback = restorable ? working : "Balanced";
  return (
    <>
      <p>{paired
        ? "Choose a simulated target for the next start. Your gaming PC’s display stays unchanged."
        : "Pair a gaming PC to choose a streaming target. No hardware profiles are verified."}</p>
      <fieldset ref={radios} className="pref-presets" disabled={!paired}>
        <legend className="sr-only">Quality preset</legend>
        {choices.map((name) => {
          const unavailable = !supported(name, limited);
          return (
            <label key={name}>
              <input type="radio" name="quality" aria-label={name} checked={quality === name}
                aria-describedby={`target-${profiles[name].mbps}`} disabled={unavailable}
                onChange={() => rejected ? setConfirm(name) : prefs.choose(name)} />
              <span id={`target-${profiles[name].mbps}`}>
                <strong>{name}</strong>
                <span>{profiles[name].description}</span>
                <small>{unavailable ? "Unavailable · exceeds 8 Mb/s" : target(name)}</small>
              </span>
            </label>
          );
        })}
      </fieldset>
      {paired && (
        <>
          <div className="pref-section">
            <strong>Requested · {quality} · {target(quality)}</strong>
            <p>Actual resolution, frame rate and bitrate unavailable in this simulation.</p>
            {rejected && <p role="alert">Request declined. This pair’s simulated limit is 8 Mb/s. Confirm another choice to continue.</p>}
          </div>
          <div className="pref-row">
            <div>
              <strong>Saved for this pair · {working ?? "None"}</strong>
              <p>{working && !restorable
                ? "Saved preset unavailable under the current limit."
                : "Use Session settings during playback to save a working preset."}</p>
            </div>
            {(rejected || (restorable && working !== quality)) && (
              <button type="button" className="action secondary" onClick={() => setConfirm(fallback)}>
                {restorable ? "Restore" : "Use"} {fallback}
              </button>
            )}
          </div>
          <label className="pref-fixture">
            <input type="checkbox" checked={limited}
              onChange={(event) => prefs.setLimited(event.target.checked)} />
            Simulate an 8 Mb/s limit for this pair until restart
          </label>
        </>
      )}
      <p>1440p60 is unavailable. It requires a separately qualified pair.</p>
      {confirm && (
        <Confirm title={`Request ${confirm}?`} confirm={`Confirm ${confirm}`}
          onClose={() => {
            setConfirm(undefined);
            // The restore button disappears after confirmation.
            if (document.activeElement === document.body) {
              radios.current?.querySelector<HTMLInputElement>(":checked:enabled")?.focus();
            }
          }} onConfirm={() => prefs.choose(confirm)}>
          <p>Replace {quality} with {confirm} ({target(confirm)}) at the next start.</p>
        </Confirm>
      )}
    </>
  );
}

type PanelProps = {
  prefs: Preferences;
  role: Role;
  paired: boolean;
  onBack: () => void;
  onResetAppearance: () => void;
};

export function PreferencesPanel({ prefs, role, paired, onBack, onResetAppearance }: PanelProps) {
  const accounts = useContext(AccountSections);
  const [section, setSection] = useState<Section>(accounts?.initial ?? "General");
  const [reset, setReset] = useState(false);
  const [notice, setNotice] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const laptop = role === "laptop";
  const device = laptop ? "Laptop" : "Gaming PC";
  const pairing = paired ? "Paired" : "No paired device";
  useEffect(() => { heading.current?.focus(); }, []);

  function content() {
    switch (section) {
      case "Account":
      case "Security":
        return accounts?.content(section, (next) => {
          setSection(next);
          document.getElementById("pref-" + next)?.focus();
          document.querySelector<HTMLSelectElement>(".pref-select")?.focus();
        });
      case "General":
        return (
          <>
            <div className="pref-device">
              <span className="host-icon"><Icon name={laptop ? "laptop" : "monitor"} /></span>
              <div>
                <strong>{device} · This device</strong>
                <p>{pairing}</p>
              </div>
            </div>
            <div className="pref-section">
              <strong>On launch</strong>
              <p>{laptop
                ? "Choose when to connect. The gaming PC approves sharing, audio and input each time."
                : "Sharing stays off until you approve a connection. You choose the display and permissions each time."}</p>
            </div>
            <div className="pref-row">
              <div>
                <strong>Restore defaults</strong>
                <p>Preview changes for this {laptop ? "laptop" : "gaming PC"}. Pairing stays intact.</p>
              </div>
              <button type="button" className="action secondary" onClick={() => setReset(true)}>
                <Icon name="retry" /> Preview reset
              </button>
            </div>
            <p role="status" className={notice ? undefined : "sr-only"}>{notice}</p>
          </>
        );
      case "Streaming":
        return laptop ? <QualitySettings prefs={prefs} paired={paired} /> : (
          <div className="pref-section">
            <strong>Display approval · Each session</strong>
            <p>Select a display when a laptop requests a connection. Only the laptop can request a quality preset.</p>
            <p>Live streaming and display changes are unavailable in this simulation.</p>
          </div>
        );
      case "Audio":
        return laptop ? (
          <>
            <p>Adjust Stream I/O playback immediately on this laptop. The gaming PC’s sound stays unchanged.</p>
            <div className="pref-section">
              <strong>Local playback · {prefs.muted ? "Muted" : `${prefs.volume}%`}</strong>
              <LocalVolume prefs={prefs} />
            </div>
            <div className="pref-section">
              <strong>Output · Each session</strong>
              <p>The gaming PC must allow audio first. Then choose a simulated output in Session settings. Your volume and mute stay local, even after forgetting a PC.</p>
            </div>
          </>
        ) : (
          <div className="pref-section">
            <strong>Game audio · Off by default</strong>
            <p>Allow audio when approving a connection. The laptop controls its own volume and output. Microphone and live playback are unavailable.</p>
          </div>
        );
      case "Input":
        return (
          <div className="pref-section">
            <strong>Keyboard and mouse · Off by default</strong>
            <p>{laptop
              ? "The gaming PC must allow input for each session. A saved pairing never grants control."
              : "Allow input only when approving a connection. This permission expires when sharing stops."}</p>
            <p>Real input forwarding is unavailable in this simulation.</p>
          </div>
        );
      case "Appearance":
        return (
          <div className="pref-row">
            <span className="swatch" aria-hidden="true" />
            <div>
              <strong>Theme · Immediate</strong>
              <p>Use the theme picker in the header to change this device’s colors or follow the system.</p>
            </div>
            <button type="button" className="action secondary" onClick={() => {
              const trigger = document.querySelector<HTMLButtonElement>(".theme-trigger");
              trigger?.focus();
              trigger?.click();
            }}>Choose theme</button>
          </div>
        );
      case "Devices":
        return (
          <div className="pref-section">
            <strong>{pairing}</strong>
            <p>{paired
              ? "Manage pairing from the home screen. Forgetting removes this pair’s quality presets and keeps local volume, mute and theme choices."
              : "Start pairing on the laptop, then confirm on both devices. Resetting preferences cannot pair devices."}</p>
          </div>
        );
      case "Diagnostics":
        return (
          <div className="pref-section">
            <strong>Session reports</strong>
            <p>{laptop
              ? "Open Diagnostics during playback to mark a stutter. Use Last session on the home screen after playback for a summary."
              : "Open Diagnostics on the laptop during playback to review session details."}</p>
            <p>Only simulated data is available. There are no hardware or network measurements.</p>
          </div>
        );
    }
  }

  return (
    <section className="prefs" aria-labelledby="pref-heading">
      <div className="pref-heading">
        <div>
          <h1 id="pref-heading" ref={heading} tabIndex={-1}>Preferences</h1>
          <p>{device} · {accounts ? "Account and device settings" : "Local settings"}</p>
        </div>
        <button type="button" className="action secondary" onClick={onBack}>Back</button>
      </div>
      {prefs.storageError && <StorageWarning />}
      <div className="pref-layout">
        <Navigation section={section} change={(next) => { setSection(next); setNotice(""); }} />
        <div id="pref-body" role="tabpanel" aria-labelledby="pref-section" tabIndex={0}>
          <h2 id="pref-section">{section}</h2>
          {content()}
        </div>
      </div>
      {reset && (
        <Confirm title={`Reset ${device} preferences?`} confirm="Restore defaults"
          onClose={() => setReset(false)}
          onConfirm={() => {
            prefs.reset();
            onResetAppearance();
            setNotice(`${device} preferences restored.`);
          }}>
          <ul>
            <li>Theme → Ocean Depths now</li>
            {laptop && <li>Playback → 70% volume, muted now</li>}
            {laptop && paired && <li>Streaming → Balanced at next start, saved preset cleared</li>}
          </ul>
          <p>Pairing, permissions and the other device’s settings stay unchanged.</p>
        </Confirm>
      )}
    </section>
  );
}
