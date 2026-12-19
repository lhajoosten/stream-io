import { Heading, Note, Steps, Actions, Button, Check, inputClasses } from "./Controls";
import { useState, type ReactNode } from "react";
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
    <label className="flex cursor-pointer items-start gap-3 rounded-xl border border-slate-300 bg-white px-4 py-2 hover:border-teal-700 has-checked:border-teal-700 has-checked:bg-teal-50 has-checked:inset-ring has-checked:inset-ring-teal-700 sm:items-center sm:gap-4 dark:border-slate-700 dark:bg-slate-900 dark:hover:border-teal-300 dark:has-checked:border-teal-300 dark:has-checked:bg-teal-950 dark:has-checked:inset-ring-teal-300">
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
  device,
}: {
  role: Role;
  choose: (choice: Choice) => void;
  initial?: Choice;
  device?: { controls: ReactNode; changing: boolean };
}) {
  const [picked, setPicked] = useState(initial?.preset);
  const laptop = role === "laptop";
  return (
    <>
      <Heading>Test your setup</Heading>
      <p>
        {device
          ? "Test motion over your private LAN. Desktop capture, audio and input stay off."
          : "Send a moving test pattern from the gaming PC to the laptop over your private LAN. Desktop capture, audio and remote input stay off."}
      </p>
      {device?.controls}
      <fieldset className="min-w-0 space-y-2" disabled={device?.changing}>
        <legend className="mb-3 font-semibold text-teal-700 dark:text-teal-300">
          1 of 2 · Choose a preset{device && " · 1080p60 requested"}
        </legend>
        {(Object.keys(profiles) as Profile[]).map((name) => (
          <Preset key={name} name={name} picked={picked} pick={setPicked} />
        ))}
        {laptop && <Preset name="Saved" picked={picked} pick={setPicked} />}
      </fieldset>
      {!device && (
        <Note>
          Every preset requests 1080p at 60 fps with low-latency encoding. Actual quality and delay depend on
          your setup.
        </Note>
      )}
      <Actions align="end">
        <span className="sm:mr-auto">
          {laptop ? "Start on the gaming PC first." : "Choose the same preset on the laptop."}
        </span>
        <Button
          disabled={!picked || device?.changing}
          onClick={() => picked && choose({ preset: picked, save: false, presenter: "gdi" })}
        >
          Review test
        </Button>
      </Actions>
    </>
  );
}

type ReviewProps = {
  role: Role;
  inAppApproval: boolean;
  adapter?: number;
  choice: Choice;
  retry: boolean;
  back: () => void;
  start: () => void;
  change: (choice: Choice) => void;
};

export function Review(props: ReviewProps) {
  const { role, choice, retry, change } = props;
  const laptop = role === "laptop";
  return (
    <>
      <ReviewHeading {...props} />
      {laptop && !retry && <PresenterPicker choice={choice} change={props.change} />}
      <ReviewSteps {...props} />
      {laptop && !retry && choice.preset !== "Saved" && (
        <Check checked={choice.save} change={(save) => change({ ...choice, save })}>
          Replace this pair’s saved preset only if this test succeeds.
        </Check>
      )}
      {retry && <Note>Both devices must authenticate again. This test won’t replace a saved preset.</Note>}
      <ReviewActions {...props} />
    </>
  );
}

function PresenterPicker({ choice, change }: Pick<ReviewProps, "choice" | "change">) {
  return (
    <fieldset className="min-w-0">
      <legend className="font-semibold text-teal-700 dark:text-teal-300">Player for this test only</legend>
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
              onChange={() => change({ ...choice, presenter })}
            />
            {presenters[presenter]}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

function ReviewSteps({ role, inAppApproval, choice, retry }: ReviewProps) {
  const laptop = role === "laptop";
  return (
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
        {inAppApproval
          ? choice.preset === "Saved"
            ? "Match the gaming PC to this pair’s saved preset. If unsure, go back and choose a named preset."
            : "Choose the same preset on both devices. Only a generated pattern is sent. No desktop, audio or input."
          : "Check the local prompt on each device. Decline if the presets or approvals differ. No fallback or automatic retry."}
      </span>
    </Steps>
  );
}

function ReviewActions({ inAppApproval, retry, back, start }: ReviewProps) {
  const action = retry ? "Start retry" : "Start live test";
  return (
    <>
      <p id="start-confirmation" className="text-sm leading-6">
        {inAppApproval ? (
          <>
            <strong>{action}</strong> approves one motion test on this device. Choose it only with permission
            and after completing the checks.
          </>
        ) : (
          <>
            By choosing <strong>{action}</strong>, you confirm you have permission for this test and completed
            the checks.
          </>
        )}
      </p>
      <Actions align="end">
        <Button variant="secondary" onClick={back}>
          {retry ? "Cancel retry" : "Change preset"}
        </Button>
        <Button
          aria-describedby="start-confirmation"
          onClick={(event) => {
            // A second click on Review can land on Start after navigation.
            if (event.detail <= 1) start();
          }}
        >
          {action}
        </Button>
      </Actions>
    </>
  );
}

function ReviewHeading({ inAppApproval, role, adapter, choice, retry }: ReviewProps) {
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
          {choice.preset === "Saved" && !inAppApproval && " · check the local prompt"}
        </strong>{" "}
        · 1920 × 1080 at 60 pictures/s requested
        {adapter !== undefined && ` · Adapter ${adapter}`}
        {laptop && retry && ` · ${presenters[choice.presenter]}`}
      </p>
    </>
  );
}
