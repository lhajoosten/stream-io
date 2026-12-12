import { Heading, Note, Steps, Actions, Button, Check, inputClasses } from "./Controls";
import { useState } from "react";
import { presenters, profiles, requestLabel, type Choice, type Profile, type Role } from "./live";

type PresetName = Choice["preset"];

function Preset({
  name,
  picked,
  pick,
}: {
  name: PresetName;
  picked?: PresetName;
  pick: (name: PresetName) => void;
}) {
  const profile = name === "Saved" ? undefined : profiles[name];
  return (
    <label className="flex cursor-pointer items-start gap-3 rounded-xl border border-slate-300 bg-white px-4 py-2.5 hover:border-teal-700 has-checked:border-teal-700 has-checked:bg-teal-50 has-checked:inset-ring has-checked:inset-ring-teal-700 sm:items-center sm:gap-4 dark:border-slate-700 dark:bg-slate-900 dark:hover:border-teal-300 dark:has-checked:border-teal-300 dark:has-checked:bg-teal-950 dark:has-checked:inset-ring-teal-300">
      <input
        className={inputClasses}
        type="radio"
        name="preset"
        checked={picked === name}
        onChange={() => pick(name)}
      />
      <span className="flex flex-1 flex-col gap-1 sm:flex-row sm:items-center sm:justify-between sm:gap-4">
        <span>
          <strong className="block text-lg leading-6 text-slate-950 dark:text-slate-100">{name}</strong>
          <span className="text-sm leading-6">
            {profile?.detail ?? "Restore this pair’s last saved preset, if available."}
          </span>
        </span>
        {profile && (
          <b className="shrink-0 text-teal-700 tabular-nums dark:text-teal-300">{profile.rate} Mbps</b>
        )}
      </span>
    </label>
  );
}

export function Presets({
  role,
  choose,
  initial,
}: {
  role: Role;
  choose: (choice: Choice) => void;
  initial?: Choice;
}) {
  const [picked, setPicked] = useState(initial?.preset);
  const laptop = role === "laptop";
  return (
    <>
      <Heading>Test your setup</Heading>
      <p>
        Send a moving test pattern from the gaming PC to the laptop over your private LAN. Desktop capture,
        audio and remote input stay off.
      </p>
      <fieldset className="min-w-0 space-y-2">
        <legend className="mb-3 font-semibold text-teal-700 dark:text-teal-300">
          1 of 2 · Choose a preset
        </legend>
        {(Object.keys(profiles) as Profile[]).map((name) => (
          <Preset key={name} name={name} picked={picked} pick={setPicked} />
        ))}
        {laptop && <Preset name="Saved" picked={picked} pick={setPicked} />}
      </fieldset>
      <Note>
        Every preset requests 1080p at 60 fps with low-latency encoding. Actual quality and delay depend on
        your setup.
      </Note>
      <Actions>
        <Button
          disabled={!picked}
          onClick={() => picked && choose({ preset: picked, save: false, presenter: "gdi" })}
        >
          Review test
        </Button>
        <span>{laptop ? "Start on the gaming PC first." : "Choose the same preset on the laptop."}</span>
      </Actions>
    </>
  );
}

export function Review({
  role,
  choice,
  retry,
  back,
  start,
  change,
}: {
  role: Role;
  choice: Choice;
  retry: boolean;
  back: () => void;
  start: () => void;
  change: (choice: Choice) => void;
}) {
  const [ready, setReady] = useState(false);
  const laptop = role === "laptop";
  return (
    <>
      <p className="font-semibold text-teal-700 dark:text-teal-300">
        {retry ? "One retry · Same paired devices" : "2 of 2 · Review test"}
      </p>
      <Heading>{laptop ? "Receive the test pattern" : "Send the test pattern"}</Heading>
      <p>
        <strong>
          {requestLabel(choice.preset)}
          {choice.preset === "Saved" && " · check the local prompt"}
        </strong>{" "}
        · 1920 × 1080 at 60 pictures/s requested
        {laptop && retry && ` · ${presenters[choice.presenter]}`}
      </p>
      {laptop && !retry && (
        <fieldset className="min-w-0">
          <legend className="font-semibold text-teal-700 dark:text-teal-300">
            Player for this test only
          </legend>
          <div className="flex flex-wrap gap-x-6 gap-y-1">
            {(["gdi", "d3d11"] as const).map((presenter) => (
              <label
                key={presenter}
                className="flex cursor-pointer items-start gap-3 py-1 text-slate-950 dark:text-slate-100"
              >
                <input
                  type="radio"
                  name="presenter"
                  className={inputClasses}
                  checked={choice.presenter === presenter}
                  onChange={() => {
                    setReady(false);
                    change({ ...choice, presenter });
                  }}
                />
                {presenters[presenter]}
              </label>
            ))}
          </div>
        </fieldset>
      )}
      <Steps>
        <span>
          {retry
            ? "Check that both tests, the player and listener have closed. Confirm the same pairing and get fresh permission on both devices."
            : "Confirm approval for this pair, private LAN, reviewed programs and adapters. Close other sessions on both devices."}
        </span>
        <span>
          {laptop
            ? "Start the test on the gaming PC first. Connect here during its 60-second listening window."
            : "Start here first. Once approved, the gaming PC listens for up to 60 seconds. Start on the laptop during that time."}
        </span>
        <span>
          Check the local prompt on each device. Decline if the presets or approvals differ. No fallback or
          automatic retry.
        </span>
      </Steps>
      {laptop && !retry && choice.preset !== "Saved" && (
        <Check checked={choice.save} change={(save) => change({ ...choice, save })}>
          Replace this pair’s saved preset only if this test succeeds.
        </Check>
      )}
      {retry && <Note>Both devices must authenticate again. This test won’t replace a saved preset.</Note>}
      <Check checked={ready} change={setReady}>
        I have permission for this synthetic test and completed the checks.
      </Check>
      <Actions>
        <Button disabled={!ready} onClick={start}>
          {retry ? "Start retry" : "Start live test"}
        </Button>
        <Button variant="secondary" onClick={back}>
          {retry ? "Cancel retry" : "Change preset"}
        </Button>
      </Actions>
    </>
  );
}
