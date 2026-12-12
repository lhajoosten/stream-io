import type { Ref } from "react";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import type { Reason } from ".";

const testCases = [
  ["Missing host", "Host unavailable"],
  ["Software fallback", "Software fallback"],
  ["Stalled presentation", "Presentation stalled"],
] as const;
const playCases = [
  ["Timeout", "Connection timed out"],
  ["Lost connection", "Connection lost"],
  ["Display loss", "Display unavailable"],
  ["Revoke access", "Access revoked"],
  ["Unconfirmed cleanup", "Cleanup unconfirmed"],
] as const;

export function SimulationCases({
  test,
  open,
  stop,
}: {
  test: boolean;
  open: boolean;
  stop: (reason: Reason) => void;
}) {
  return (
    <Actions id="sp-simulations" className="sp-cases" hidden={!open}>
      {(test ? testCases : playCases).map(([label, reason]) => (
        <Button key={label} variant="secondary" onClick={() => stop(reason)}>
          {label}
        </Button>
      ))}
    </Actions>
  );
}

export function PracticeControl({
  ref,
  available,
  practicing,
  onToggle,
}: {
  ref: Ref<HTMLButtonElement>;
  available: boolean;
  practicing: boolean;
  onToggle: () => void;
}) {
  return (
    <div className="sp-practice-controls flex items-center gap-3">
      <Button
        ref={ref}
        disabled={!available}
        variant={practicing ? "primary" : "secondary"}
        aria-describedby="sp-instructions"
        onMouseDown={(event) => {
          if (practicing) event.preventDefault();
        }}
        onClick={onToggle}
      >
        {practicing ? "Stop practice" : "Start practice"}
      </Button>
      <div id="sp-instructions">
        <strong>Local practice {practicing ? "on" : "off"}</strong>
        <p>Click or use arrows · Esc to stop</p>
      </div>
    </div>
  );
}

export function PlaybackStatus({
  test,
  pcName,
  inputAllowed,
  quality,
}: {
  test: boolean;
  pcName: string;
  inputAllowed: boolean;
  quality: string;
}) {
  return (
    <div className="sp-readout mr-auto">
      {test ? (
        <>
          <strong>15-second preview · {pcName}</strong>
          <p>Generated here. LAN, capture, audio and input are off.</p>
        </>
      ) : (
        <>
          <strong>{inputAllowed ? "Input approved (simulated)" : "Input off at host"}</strong>
          <p>{quality} requested · No live profile</p>
          <p id="sp-stop-note">Disconnect ends sharing. Your game stays open.</p>
        </>
      )}
    </div>
  );
}
