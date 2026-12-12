import { useContext, useEffect, useRef, useState } from "react";
import { pageTitle } from "../everyday/Layout";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { Panel, PanelPair } from "../ui/Panel";
import { LocalVolume, StorageWarning } from "./Playback";
import { AccountNavigation, AccountSections, Navigation, type Section } from "./Navigation";
import { ResetPreferences } from "./ResetPreferences";
import { Setting, SettingRow, settingLabel, sectionHeading } from "./Setting";
import { QualitySettings } from "./QualitySettings";
import type { Preferences, Role } from "./usePreferences";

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
      <div className="flex items-center gap-3 rounded-xl bg-surface p-4">
        <span className="grid size-11 flex-none place-items-center rounded-lg bg-selected text-accent *:size-6 max-[1121px]:h-9 max-[1121px]:w-8.5 max-[1121px]:*:size-5">
          <Icon name={laptop ? "laptop" : "monitor"} />
        </span>
        <div>
          <strong className={settingLabel}>{device} · This device</strong>
          <p className="text-[13px] text-muted">{pairing}</p>
        </div>
      </div>
      <Setting label="On launch">
        <p className="text-muted">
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
            <p className="text-muted">
              Select a display when a laptop requests a connection. Only the laptop can request a quality
              preset.
            </p>
            <p className="text-muted">
              Live streaming and display changes are unavailable in this simulation.
            </p>
          </Setting>
        );
      case "Audio":
        return laptop ? (
          <>
            <p className="text-muted">
              Adjust Stream I/O playback immediately on this laptop. The gaming PC’s sound stays unchanged.
            </p>
            <Setting label={<>Local playback · {prefs.muted ? "Muted" : `${prefs.volume}%`}</>}>
              <LocalVolume prefs={prefs} />
            </Setting>
            <Setting label="Output · Each session">
              <p className="text-muted">
                The gaming PC must allow audio first. Then choose a simulated output in Session settings. Your
                volume and mute stay local, even after forgetting a PC.
              </p>
            </Setting>
          </>
        ) : (
          <Setting label="Game audio · Off by default">
            <p className="text-muted">
              Allow audio when approving a connection. The laptop controls its own volume and output.
              Microphone and live playback are unavailable.
            </p>
          </Setting>
        );
      case "Input":
        return (
          <Setting label="Keyboard and mouse · Off by default">
            <p className="text-muted">
              {laptop
                ? "The gaming PC must allow input for each session. A saved pairing never grants control."
                : "Allow input only when approving a connection. This permission expires when sharing stops."}
            </p>
            <p className="text-muted">Real input forwarding is unavailable in this simulation.</p>
          </Setting>
        );
      case "Appearance":
        return (
          <SettingRow
            leading={
              <span
                className="size-10.5 flex-none rounded-full bg-(image:--swatch) forced-color-adjust-none"
                aria-hidden="true"
              />
            }
            label="Theme · Immediate"
            action={
              <Button
                variant="secondary"
                className="max-[521px]:w-full"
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
            <p className="text-muted">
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
            <p className="text-muted">
              {laptop
                ? "Open Diagnostics during playback to mark a stutter. Use Last session on the home screen after playback for a summary."
                : "Open Diagnostics on the laptop during playback to review session details."}
            </p>
            <p className="text-muted">
              Only simulated data is available. There are no hardware or network measurements.
            </p>
          </Setting>
        );
    }
  }

  return (
    <section className="text-sm leading-normal text-foreground accent-accent" aria-labelledby="pref-heading">
      <div className="mt-5 mb-6 flex flex-wrap items-center justify-between gap-3 max-[781px]:my-3.5">
        <div>
          <h1 className={pageTitle} id="pref-heading" ref={heading} tabIndex={-1}>
            Preferences
          </h1>
          <p className="mt-1.5 text-muted">
            {device} · {accounts ? "Account and device settings" : "Local settings"}
          </p>
        </div>
        <Button variant="secondary" onClick={onBack}>
          Back
        </Button>
      </div>
      {prefs.storageError && (
        <div className="mb-4">
          <StorageWarning />
        </div>
      )}
      <PanelPair className="pref-layout gap-6 max-[781px]:grid-cols-1 max-[781px]:gap-3.5">
        <Navigation section={section} change={setSection} />
        <Panel
          className="grid content-center gap-5 p-[clamp(18px,2.5vw,32px)] @container focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus"
          id="pref-body"
          role="tabpanel"
          aria-labelledby="pref-section"
          tabIndex={0}
          header={
            <h2 className={sectionHeading} id="pref-section">
              {section}
            </h2>
          }
        >
          {content()}
        </Panel>
      </PanelPair>
    </section>
  );
}
