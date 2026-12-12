import { useContext, useEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { Panel, PanelPair } from "../ui/Panel";
import { LocalVolume, StorageWarning } from "./Playback";
import { AccountNavigation, AccountSections, Navigation, type Section } from "./Navigation";
import { ResetPreferences } from "./ResetPreferences";
import { Setting, SettingRow } from "./Setting";
import { QualitySettings } from "./QualitySettings";
import type { Preferences, Role } from "./usePreferences";
import "./preferences.css";

export { AccountSections, type AccountTab } from "./Navigation";
export { usePreferences, forgetPlaybackPreferences, type Preferences } from "./usePreferences";

type PanelProps = {
  prefs: Preferences;
  role: Role;
  paired: boolean;
  onBack: () => void;
};

function General({ prefs, laptop, paired }: Pick<PanelProps, "prefs" | "paired"> & { laptop: boolean }) {
  const device = laptop ? "Laptop" : "Gaming PC";
  const pairing = paired ? "Paired" : "No paired device";
  return (
    <>
      <div className="pref-device flex items-center gap-3 rounded-xl bg-surface p-4">
        <span className="host-icon">
          <Icon name={laptop ? "laptop" : "monitor"} />
        </span>
        <div>
          <strong>{device} · This device</strong>
          <p>{pairing}</p>
        </div>
      </div>
      <Setting label="On launch">
        <p>
          {laptop
            ? "Choose when to connect. The gaming PC approves sharing, audio and input each time."
            : "Sharing stays off until you approve a connection. You choose the display and permissions each time."}
        </p>
      </Setting>
      <ResetPreferences variant="general" prefs={prefs} laptop={laptop} paired={paired} />
    </>
  );
}

export function PreferencesPanel({ prefs, role, paired, onBack }: PanelProps) {
  const accounts = useContext(AccountSections);
  const [section, setSection] = useState<Section>(accounts?.initial ?? "General");
  const heading = useRef<HTMLHeadingElement>(null);
  const laptop = role === "laptop";
  const device = laptop ? "Laptop" : "Gaming PC";
  const pairing = paired ? "Paired" : "No paired device";
  useEffect(() => {
    heading.current?.focus();
  }, []);

  function content() {
    switch (section) {
      case "Account":
      case "Security":
        return (
          <AccountNavigation.Provider
            value={{
              tab: section,
              change: (next) => {
                setSection(next);
                document.getElementById("pref-" + next)?.focus();
                document.querySelector<HTMLSelectElement>(".pref-select")?.focus();
              },
            }}
          >
            {accounts?.settings}
          </AccountNavigation.Provider>
        );
      case "General":
        return <General prefs={prefs} laptop={laptop} paired={paired} />;
      case "Streaming":
        return laptop ? (
          <QualitySettings prefs={prefs} paired={paired} />
        ) : (
          <Setting label="Display approval · Each session">
            <p>
              Select a display when a laptop requests a connection. Only the laptop can request a quality
              preset.
            </p>
            <p>Live streaming and display changes are unavailable in this simulation.</p>
          </Setting>
        );
      case "Audio":
        return laptop ? (
          <>
            <p>
              Adjust Stream I/O playback immediately on this laptop. The gaming PC’s sound stays unchanged.
            </p>
            <Setting label={<>Local playback · {prefs.muted ? "Muted" : `${prefs.volume}%`}</>}>
              <LocalVolume prefs={prefs} />
            </Setting>
            <Setting label="Output · Each session">
              <p>
                The gaming PC must allow audio first. Then choose a simulated output in Session settings. Your
                volume and mute stay local, even after forgetting a PC.
              </p>
            </Setting>
          </>
        ) : (
          <Setting label="Game audio · Off by default">
            <p>
              Allow audio when approving a connection. The laptop controls its own volume and output.
              Microphone and live playback are unavailable.
            </p>
          </Setting>
        );
      case "Input":
        return (
          <Setting label="Keyboard and mouse · Off by default">
            <p>
              {laptop
                ? "The gaming PC must allow input for each session. A saved pairing never grants control."
                : "Allow input only when approving a connection. This permission expires when sharing stops."}
            </p>
            <p>Real input forwarding is unavailable in this simulation.</p>
          </Setting>
        );
      case "Appearance":
        return (
          <SettingRow
            leading={<span className="swatch" aria-hidden="true" />}
            label="Theme · Immediate"
            action={
              <Button
                variant="secondary"
                onClick={() => {
                  const trigger = document.querySelector<HTMLButtonElement>(".theme-trigger");
                  trigger?.focus();
                  trigger?.click();
                }}
              >
                Choose theme
              </Button>
            }
          >
            Use the theme picker in the header to change this device’s colors or follow the system.
          </SettingRow>
        );
      case "Devices":
        return (
          <Setting label={pairing}>
            <p>
              {!paired
                ? "Start pairing on the laptop, then confirm on both devices. Resetting preferences cannot pair devices."
                : laptop
                  ? "Go back to the laptop home screen and choose Forget this PC. Confirm to remove the pairing and its saved quality presets. Local volume, mute and theme choices stay."
                  : "Go back to Host center and choose Revoke laptop access. Confirm to block the laptop and remove the pairing. You’ll need to pair again to reconnect."}
            </p>
          </Setting>
        );
      case "Diagnostics":
        return (
          <Setting label="Session reports">
            <p>
              {laptop
                ? "Open Diagnostics during playback to mark a stutter. Use Last session on the home screen after playback for a summary."
                : "Open Diagnostics on the laptop during playback to review session details."}
            </p>
            <p>Only simulated data is available. There are no hardware or network measurements.</p>
          </Setting>
        );
    }
  }

  return (
    <section className="prefs" aria-labelledby="pref-heading">
      <div className="pref-heading mt-5 mb-6 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 id="pref-heading" ref={heading} tabIndex={-1}>
            Preferences
          </h1>
          <p>
            {device} · {accounts ? "Account and device settings" : "Local settings"}
          </p>
        </div>
        <Button variant="secondary" onClick={onBack}>
          Back
        </Button>
      </div>
      {prefs.storageError && <StorageWarning />}
      <PanelPair className="pref-layout gap-6">
        <Navigation section={section} change={setSection} />
        <Panel
          className="grid content-center gap-5 p-[clamp(18px,2.5vw,32px)] @container"
          id="pref-body"
          role="tabpanel"
          aria-labelledby="pref-section"
          tabIndex={0}
          header={<h2 id="pref-section">{section}</h2>}
        >
          {content()}
        </Panel>
      </PanelPair>
    </section>
  );
}
