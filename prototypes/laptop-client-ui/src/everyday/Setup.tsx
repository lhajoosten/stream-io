import { Panel, PanelPair } from "../ui/Panel";
import { Field } from "../ui/Field";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { useEffect, useState } from "react";
import { Icon } from "../Icon";
import { Devices } from "./Devices";
import { expired, lifetime, laptopNames, pcNames, type Bookmark, type Step } from "./pairing";

const steps = {
  laptop: ["Laptop", "Prepare your laptop", "Continue on gaming PC"],
  host: ["Gaming PC", "Prepare your gaming PC", "Compare on laptop"],
  checkPC: ["Laptop", "Check the gaming PC", "Confirm PC"],
  checkLaptop: ["Gaming PC", "Check the laptop", "Confirm laptop"],
} as const;

// Invented full-length samples for the comparison exercise only.
const samples = {
  pc: "82AB 19E4 D653 3FE1 B42F 1A9A 4847 66B1 580A 431B 3138 51AC 048D 0F72 6B9E 77CD",
  laptop: "F35C C408 0A0B 1B9A 954E 2E54 820F 432D 7174 43D6 B24E 43D3 119B C945 50CE 1FD2",
};

function DeviceName<Name extends string>({
  label,
  choices,
  value,
  onChange,
}: {
  label: string;
  choices: readonly Name[];
  value: Name;
  onChange: (value: Name) => void;
}) {
  return (
    <Field className="ep-field" htmlFor="ep-name" label={label}>
      <select
        id="ep-name"
        value={value}
        onChange={(event) => {
          const selected = choices.find((name) => name === event.currentTarget.value);
          if (selected) onChange(selected);
        }}
      >
        {choices.map((name) => (
          <option key={name}>{name}</option>
        ))}
      </select>
    </Field>
  );
}

export function Setup({
  pair,
  step,
  advance,
  waiting,
  review,
  cancel,
  reject,
  demo,
}: {
  pair: Bookmark;
  step: Step;
  advance: (next: Bookmark) => void;
  waiting: boolean;
  review: () => void;
  cancel: () => void;
  reject: (reason: string) => void;
  demo: () => void;
}) {
  const [pc, setPC] = useState(pair.pc);
  const [laptop, setLaptop] = useState(pair.laptop);
  const [role, title, action] = steps[step];
  const check = step === "checkPC" || step === "checkLaptop";
  const peer = step === "checkPC" ? pair.pc : pair.laptop;
  const sample = step === "checkPC" ? samples.pc : samples.laptop;
  const timeout = "Confirmation expired. Pair again and compare both devices.";
  const next = { laptop: "host", host: "checkPC", checkPC: "checkLaptop", checkLaptop: "paired" } as const;

  useEffect(() => {
    if (!check) return;
    const timer = window.setTimeout(() => reject(timeout), pair.started + lifetime - Date.now());
    return () => window.clearTimeout(timer);
  }, [pair, check, reject]);

  function confirm() {
    if (expired(pair)) return reject(timeout);
    if (waiting) return review();
    advance({ ...pair, step: next[step], pc, laptop, started: step === "host" ? Date.now() : pair.started });
  }

  return (
    <>
      <div className="ep-title">
        <h1>{waiting ? "Waiting for confirmation on the gaming PC" : title}</h1>
        <p>
          {waiting
            ? "Laptop · One check left"
            : `Step ${Object.keys(steps).indexOf(step) + 1} of 4 · Use the ${role.toLowerCase()}`}
        </p>
      </div>
      <PanelPair className="ep-layout gap-[22px]">
        <Panel className="ep-panel">
          {step === "laptop" && (
            <>
              <h2>Watch and control your game</h2>
              <p>
                The laptop asks to connect. For real play, you’ll need Windows, a supported decoder and access
                to both devices on the same private LAN.
              </p>
              <DeviceName
                label="Name for this PC on your laptop"
                value={pc}
                choices={pcNames}
                onChange={setPC}
              />
              <p>Choose a fictional name. Next, open the host center on the gaming PC.</p>
            </>
          )}
          {step === "host" && (
            <>
              <h2>Run your game and choose what to share</h2>
              <p>
                The host needs Windows, a connected display and a supported encoder. Keep both devices on your
                private LAN and within reach for confirmation.
              </p>
              <DeviceName
                label="Name for this laptop on your gaming PC"
                value={laptop}
                choices={laptopNames}
                onChange={setLaptop}
              />
              <p>Next, check the host identity and endpoint on the laptop.</p>
            </>
          )}
          {waiting ? (
            <>
              <h2>
                {pair.laptop} confirmed {pair.pc}
              </h2>
              <p>
                Switch to the gaming PC in this rehearsal to check the laptop’s fingerprint. Both checks share
                the same two-minute window.
              </p>
            </>
          ) : (
            check && (
              <>
                <h2>
                  {peer} · {step === "checkPC" ? `Host at endpoint ${pair.endpoint}` : "Laptop client"}
                </h2>
                <p>
                  Compare the entire sample fingerprint{step === "checkPC" ? " and endpoint" : ""} with the
                  other device. If anything differs, pause setup and start over.
                </p>
                <div className="ep-samples grid gap-3 rounded-xl bg-canvas p-3.5">
                  {["On " + peer, "On this " + role.toLowerCase()].map((label) => (
                    <div key={label}>
                      <strong>
                        {label}
                        {step === "checkPC" && ` · Endpoint ${pair.endpoint}`}
                      </strong>
                      <code>{sample}</code>
                    </div>
                  ))}
                </div>
                <p>
                  Both checks expire together after two minutes.{" "}
                  {step === "checkPC"
                    ? "Next, confirm the laptop on the gaming PC."
                    : "Finish here, then return to the laptop."}
                </p>
              </>
            )
          )}
          <p>Pausing keeps only confirmed steps.{check && " The two-minute timer keeps running."}</p>
          <Actions className="ep-actions">
            <Button onClick={confirm}>{waiting ? "Switch to gaming PC" : action}</Button>
            <Button variant="secondary" onClick={cancel}>
              Pause setup
            </Button>
          </Actions>
        </Panel>
        <aside className="ep-aside">
          <Devices />
          <h2>Only a pairing</h2>
          <p>
            Pairing lets this laptop request a connection. Display sharing, audio and input stay off until the
            host approves them for one session.
          </p>
          {step === "laptop" && (
            <Button variant="link" className="ep-link" onClick={demo} leading={<Icon name="offline" />}>
              Offline demo
            </Button>
          )}
        </aside>
        {check && (
          <details className="ep-fixtures">
            <summary>Simulation controls</summary>
            <Button
              variant="secondary"
              onClick={() => reject("Fingerprints don’t match. Check both devices and pair again.")}
            >
              Simulate mismatch
            </Button>
            <Button variant="secondary" onClick={() => reject(timeout)}>
              Expire confirmation
            </Button>
          </details>
        )}
      </PanelPair>
    </>
  );
}
