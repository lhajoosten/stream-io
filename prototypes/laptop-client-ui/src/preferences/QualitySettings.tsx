import { useRef, useState } from "react";
import { Button } from "../ui/Button";
import { Confirm, SettingRow, QualityRequest, settingLabel, fixture } from "./Setting";
import { choices, profiles, supported, target, type Preferences, type Quality } from "./usePreferences";

const choice =
  "my-0.5 size-4.5 flex-none cursor-pointer focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus disabled:cursor-not-allowed disabled:text-muted";

export function QualitySettings({ prefs, paired }: { prefs: Preferences; paired: boolean }) {
  const [confirm, setConfirm] = useState<Quality>();
  const radios = useRef<HTMLFieldSetElement>(null);
  const { quality, working, limited } = prefs;
  const rejected = !supported(quality, limited);
  const restorable = working && supported(working, limited);
  const fallback = restorable ? working : "Balanced";
  return (
    <>
      <p className="text-muted">
        {paired
          ? "Choose a simulated target for the next start. Your gaming PC’s display stays unchanged."
          : "Pair a gaming PC to choose a streaming target. No hardware profiles are verified."}
      </p>
      <fieldset
        ref={radios}
        className="m-0 grid min-w-0 grid-cols-3 gap-2.5 border-0 p-0 @max-[691px]:grid-cols-1"
        disabled={!paired}
      >
        <legend className="sr-only">Quality preset</legend>
        {choices.map((name) => {
          const unavailable = !supported(name, limited);
          return (
            <label
              className="group flex items-start gap-2 rounded-xl border border-line bg-panel p-3.5 has-enabled:cursor-pointer has-enabled:hover:border-muted has-enabled:hover:bg-surface has-checked:border-rim has-checked:bg-selected has-disabled:cursor-not-allowed has-disabled:text-muted forced-colors:has-checked:border-2 forced-colors:has-checked:border-[Highlight]"
              key={name}
            >
              <input
                className={choice}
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
                className="flex flex-col gap-2 self-stretch @max-[691px]:gap-1"
                id={`target-${profiles[name].mbps}`}
              >
                <strong className={settingLabel}>{name}</strong>
                <span className="text-[13px] text-muted">{profiles[name].description}</span>
                <small className="mt-auto text-xs font-semibold group-has-checked:text-accent">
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
              <p className="text-muted" role="alert">
                Request declined. This pair’s simulated limit is 8 Mb/s. Confirm another choice to continue.
              </p>
            )}
          </QualityRequest>
          <SettingRow
            variant="divided"
            label={`Saved for this pair · ${working ?? "None"}`}
            action={
              (rejected || (restorable && working !== quality)) && (
                <Button
                  className="max-[521px]:w-full"
                  variant="secondary"
                  onClick={() => setConfirm(fallback)}
                >
                  {restorable ? "Restore" : "Use"} {fallback}
                </Button>
              )
            }
          >
            {working && !restorable
              ? "Saved preset unavailable under the current limit."
              : "Use Session settings during playback to save a working preset."}
          </SettingRow>
          <label className={`${fixture} flex min-h-11 cursor-pointer items-start gap-2.5`}>
            <input
              className={choice}
              type="checkbox"
              checked={limited}
              onChange={(event) => prefs.setLimited(event.target.checked)}
            />
            Simulate an 8 Mb/s limit for this pair until restart
          </label>
        </>
      )}
      <p className="text-muted">1440p60 is unavailable. It requires a separately qualified pair.</p>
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
          <p className="text-muted">
            Replace {quality} with {confirm} ({target(confirm)}) at the next start.
          </p>
        </Confirm>
      )}
    </>
  );
}
