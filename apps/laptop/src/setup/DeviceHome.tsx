import { useEffect, useRef, useState, type RefObject } from "react";
import { bridge, desktopMode } from "./bridge";
import { Actions, Button, Heading, Note, Screen, Steps } from "./Controls";
import { SetupIcon } from "./SetupIcon";
import { Desktop } from "./DesktopHome";
import { Presets } from "./LiveOptions";
import type { Choice, Role } from "./live";

type Props = {
  role: Role;
  motion: boolean;
  setMotion: (enabled: boolean) => void;
  adapter: number;
  setAdapter: (adapter: number) => void;
  initial?: Choice;
  choose: (choice: Choice) => void;
};

type Status = "paired" | "unpaired" | "review" | "unavailable" | "checking" | "managing" | "restart";

function readStatus(value: unknown) {
  switch (value) {
    case "paired":
    case "unpaired":
    case "review":
    case "unavailable":
    case "busy":
      return value;
    default:
      throw new Error();
  }
}

const link =
  "min-h-9 cursor-pointer font-semibold underline underline-offset-4 hover:text-teal-700 focus-visible:outline-2 focus-visible:outline-offset-2 dark:hover:text-teal-300";
const adapters = Array.from({ length: 16 }, (_, index) => index);

export function DeviceHome({ role, motion, setMotion, adapter, setAdapter, initial, choose }: Props) {
  const [status, setStatus] = useState<Status>("checking");
  const [advanced, setAdvanced] = useState(false);
  const [collect, setCollect] = useState(false);
  const [selection, setSelection] = useState<"idle" | "changing" | "unchanged">("idle");
  const changing = selection === "changing";
  const main = useRef<HTMLElement>(null);
  const adapterInput = useRef<HTMLSelectElement>(null);
  const restoreFocus = useRef(false);

  // The keyed desktop resets its inventory on every adapter request.
  // Keep keyboard focus on the new picker once Rust confirms the change.
  useEffect(() => {
    if (!changing && restoreFocus.current) {
      restoreFocus.current = false;
      adapterInput.current?.focus();
    }
  }, [adapter, changing]);

  useEffect(() => {
    main.current?.focus();
    if (status !== "checking") return;
    let closed = false;
    async function check() {
      try {
        const next = readStatus(await bridge?.invoke("home_status"));
        if (closed) return;
        if (next === "busy") timer = window.setTimeout(check, 400);
        else setStatus(next);
      } catch {
        if (!closed) setStatus("unavailable");
      }
    }
    let timer = window.setTimeout(check, 0);
    return () => {
      closed = true;
      window.clearTimeout(timer);
    };
  }, [status, motion]);

  async function manage() {
    setStatus("managing");
    try {
      const reply = await bridge?.invoke("home_manage");
      setStatus(reply === "busy" ? "checking" : "unavailable");
    } catch {
      setStatus("unavailable");
    }
  }

  async function changeAdapter(value: string) {
    const index = adapters.find((n) => String(n) === value);
    if (changing || index === undefined || index === adapter) return;
    restoreFocus.current = desktopMode && !motion;
    setSelection("changing");
    try {
      const next = readStatus(await bridge?.invoke(`home_adapter_${index}`));
      if (next === "paired") setAdapter(index);
      setSelection(next === "paired" ? "idle" : "unchanged");
      setStatus(next === "busy" ? "checking" : next);
    } catch {
      // The write may have succeeded. Never start with an uncertain adapter.
      setStatus("restart");
    }
  }

  const waiting = status === "checking" || status === "managing";
  const controls = (
    <DeviceControls
      motion={motion}
      setMotion={setMotion}
      adapter={adapter}
      changing={changing}
      selection={selection}
      advanced={advanced}
      setAdvanced={setAdvanced}
      adapterInput={adapterInput}
      manage={manage}
      changeAdapter={changeAdapter}
    />
  );

  if (status === "paired" && desktopMode && !motion) {
    return (
      <Desktop
        collect={collect}
        setCollect={setCollect}
        key={`${adapter}-${selection}`}
        role={role}
        adapter={adapter}
        controls={controls}
        changing={changing}
        motion={() => setMotion(true)}
        back={() => setStatus("checking")}
      />
    );
  }

  return (
    <Screen ref={main} compact={status === "paired"}>
      {status === "paired" && (
        <Presets role={role} choose={choose} initial={initial} device={{ controls, changing }} />
      )}
      {waiting && (
        <div role="status" className="space-y-3">
          <Heading>Checking this device</Heading>
          <p>Finish any open pairing steps in Windows. The app will check again when you return.</p>
        </div>
      )}
      {status === "unpaired" && (
        <>
          <Heading>Pair your devices</Heading>
          <p>Connect your gaming PC and laptop on the same private network. Keep both screens in view.</p>
          <Steps>
            <span>Start on the gaming PC and show a pairing code.</span>
            <span>Enter the six digits on the laptop.</span>
            <span>Compare the safety number on both screens before approving on each device.</span>
          </Steps>
          <Actions align="end">
            <span className="sm:mr-auto">
              {role === "host" ? "Start here on the gaming PC." : "Have the gaming PC’s code ready."}
            </span>
            <Button onClick={manage}>Pair devices</Button>
          </Actions>
          <Note>Pairing alone never grants access to your desktop, audio or input.</Note>
        </>
      )}
      {status === "review" && (
        <>
          <Heading>Check your pairing</Heading>
          <p>Review the saved approval on this device. Compare both devices before starting a new session.</p>
          <Actions align="end">
            <Button onClick={manage}>Review pairing</Button>
          </Actions>
        </>
      )}
      {status === "unavailable" && (
        <>
          <Heading>Pairing status unavailable</Heading>
          <p>Finish any open pairing steps and check again. Pairing is required to continue.</p>
          <Actions align="end">
            <Button onClick={() => setStatus("checking")}>Check again</Button>
          </Actions>
        </>
      )}
      {status === "restart" && (
        <div role="alert">
          <Heading>Adapter selection unconfirmed</Heading>
          <p>Close and reopen Stream I/O before choosing an adapter or starting a session.</p>
        </div>
      )}
    </Screen>
  );
}

type DeviceControlsProps = Pick<Props, "motion" | "setMotion" | "adapter"> & {
  changing: boolean;
  selection: "idle" | "changing" | "unchanged";
  advanced: boolean;
  setAdvanced: (value: boolean) => void;
  adapterInput: RefObject<HTMLSelectElement | null>;
  manage: () => void;
  changeAdapter: (value: string) => void;
};

function DeviceControls(props: DeviceControlsProps) {
  const { motion, setMotion, changing, advanced, setAdvanced, manage } = props;
  return (
    <div
      className={
        desktopMode && !motion
          ? "flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-slate-200 px-4 py-2 text-sm sm:px-5 dark:border-slate-700"
          : "flex flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border border-slate-300 bg-white px-4 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
      }
    >
      {desktopMode && motion && (
        <button type="button" disabled={changing} className={link} onClick={() => setMotion(false)}>
          Back to desktop
        </button>
      )}
      <strong className="flex items-center gap-2 text-teal-700 dark:text-teal-300">
        {desktopMode && <SetupIcon name="paired" />}
        Paired here
      </strong>
      <button type="button" disabled={changing} className={link} onClick={manage}>
        Review pairing
      </button>
      {desktopMode && (
        <button
          type="button"
          className="flex min-h-9 cursor-pointer items-center gap-2 rounded-md font-semibold hover:text-teal-700 focus-visible:outline-2 focus-visible:outline-offset-2 sm:ml-auto dark:hover:text-teal-300"
          disabled={changing}
          aria-expanded={advanced}
          onClick={() => setAdvanced(!advanced)}
        >
          <SetupIcon name="settings" /> Advanced
        </button>
      )}
      <AdapterControls {...props} />
    </div>
  );
}

function AdapterControls({
  adapter,
  changing,
  selection,
  advanced,
  adapterInput,
  changeAdapter,
}: DeviceControlsProps) {
  return (
    <>
      {desktopMode && !advanced && adapter !== 0 && <span>Adapter {adapter}</span>}
      {(!desktopMode || advanced) && (
        <label className={desktopMode ? "flex items-center gap-2" : "flex items-center gap-2 sm:ml-auto"}>
          Adapter
          <select
            ref={adapterInput}
            disabled={desktopMode && changing}
            value={adapter}
            aria-busy={changing}
            className="min-h-9 rounded-lg border border-slate-500 bg-white px-2 font-semibold focus-visible:outline-2 focus-visible:outline-offset-2 dark:bg-slate-900"
            onChange={(event) => void changeAdapter(event.target.value)}
          >
            {adapters.map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
      )}
      {changing && <span role="status">Applying selection…</span>}
      {selection === "unchanged" && <span role="status">Adapter unchanged. Check your selection.</span>}
    </>
  );
}
