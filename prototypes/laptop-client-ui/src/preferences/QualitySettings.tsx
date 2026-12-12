import { useRef, useState } from "react";
import { Button } from "../ui/Button";
import { Confirm, SettingRow, QualityRequest } from "./Setting";
import { choices, profiles, supported, target, type Preferences, type Quality } from "./usePreferences";

export function QualitySettings({ prefs, paired }: { prefs: Preferences; paired: boolean }) {
  const [confirm, setConfirm] = useState<Quality>();
  const radios = useRef<HTMLFieldSetElement>(null);
  const { quality, working, limited } = prefs;
  const rejected = !supported(quality, limited);
  const restorable = working && supported(working, limited);
  const fallback = restorable ? working : "Balanced";
  return (
    <>
      <p>
        {paired
          ? "Choose a simulated target for the next start. Your gaming PC’s display stays unchanged."
          : "Pair a gaming PC to choose a streaming target. No hardware profiles are verified."}
      </p>
      <fieldset
        ref={radios}
        className="pref-presets m-0 grid min-w-0 grid-cols-3 gap-2.5 border-0 p-0"
        disabled={!paired}
      >
        <legend className="sr-only">Quality preset</legend>
        {choices.map((name) => {
          const unavailable = !supported(name, limited);
          return (
            <label className="flex items-start gap-2" key={name}>
              <input
                type="radio"
                name="quality"
                aria-label={name}
                checked={quality === name}
                aria-describedby={`target-${profiles[name].mbps}`}
                disabled={unavailable}
                onChange={() => (rejected ? setConfirm(name) : prefs.choose(name))}
              />
              <span
                data-slot="preset"
                className="flex flex-col gap-2 self-stretch"
                id={`target-${profiles[name].mbps}`}
              >
                <strong>{name}</strong>
                <span className="text-[13px] text-muted">{profiles[name].description}</span>
                <small className="mt-auto text-xs font-semibold">
                  {unavailable ? "Unavailable · exceeds 8 Mb/s" : target(name)}
                </small>
              </span>
            </label>
          );
        })}
      </fieldset>
      {paired && (
        <>
          <QualityRequest quality={quality}>
            {rejected && (
              <p role="alert">
                Request declined. This pair’s simulated limit is 8 Mb/s. Confirm another choice to continue.
              </p>
            )}
          </QualityRequest>
          <SettingRow
            variant="divided"
            label={`Saved for this pair · ${working ?? "None"}`}
            action={
              (rejected || (restorable && working !== quality)) && (
                <Button variant="secondary" onClick={() => setConfirm(fallback)}>
                  {restorable ? "Restore" : "Use"} {fallback}
                </Button>
              )
            }
          >
            {working && !restorable
              ? "Saved preset unavailable under the current limit."
              : "Use Session settings during playback to save a working preset."}
          </SettingRow>
          <label className="pref-fixture flex min-h-11 items-start gap-2.5">
            <input
              type="checkbox"
              checked={limited}
              onChange={(event) => prefs.setLimited(event.target.checked)}
            />
            Simulate an 8 Mb/s limit for this pair until restart
          </label>
        </>
      )}
      <p>1440p60 is unavailable. It requires a separately qualified pair.</p>
      {confirm && (
        <Confirm
          title={`Request ${confirm}?`}
          confirm={`Confirm ${confirm}`}
          onClose={() => {
            setConfirm(undefined);
            // The restore button disappears after confirmation.
            if (document.activeElement === document.body) {
              radios.current?.querySelector<HTMLInputElement>(":checked:enabled")?.focus();
            }
          }}
          onConfirm={() => prefs.choose(confirm)}
        >
          <p>
            Replace {quality} with {confirm} ({target(confirm)}) at the next start.
          </p>
        </Confirm>
      )}
    </>
  );
}
