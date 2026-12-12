import { Icon } from "../Icon";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { Panel, PanelPair } from "../ui/Panel";
import { DevicePanel } from "./DevicePanel";
import { Devices } from "./Devices";
import type { Bookmark } from "./pairing";
import type { Session, Display } from "./useRehearsal";

const displays = ["Display 1", "Display 2"] as const;

export function Host({
  pair,
  session,
  display,
  missing,
  choose,
  approve,
  stop,
  view,
  revoke,
  lose,
  hold,
  setHold,
  restore,
}: {
  pair: Bookmark;
  session: Session;
  display: Display | null;
  missing: Display[];
  choose: (value: Display | null) => void;
  approve: (audio: boolean, input: boolean) => void;
  stop: () => void;
  view: () => void;
  revoke: () => void;
  lose: () => void;
  hold: boolean;
  setHold: (value: boolean) => void;
  restore: () => void;
}) {
  const sharing = session.phase === "sharing";
  const requested = session.phase === "requested";
  const status = sharing ? "Sharing" : requested ? "Request pending · Sharing off" : "Paired · Not connected";
  return (
    <PanelPair className="ep-layout gap-[22px]">
      <DevicePanel
        device="laptop"
        name={pair.laptop}
        status={status}
        description={<p>{sharing ? `Viewing ${display}` : "No display shared"}</p>}
        stats={
          <>
            <div>
              <dt>Audio</dt>
              <dd>{sharing && session.audio ? "Allowed" : "Off"}</dd>
            </div>
            <div>
              <dt>Input</dt>
              <dd>{sharing && session.input ? "Allowed" : "Off"}</dd>
            </div>
          </>
        }
        actions={
          <Actions className="ep-actions">
            {requested && (
              <Button variant="secondary" onClick={stop}>
                Decline
              </Button>
            )}
            <Button variant="link" className="ep-link" onClick={revoke}>
              Revoke laptop access
            </Button>
          </Actions>
        }
      >
        {sharing ? (
          <>
            <p>
              Stopping clears the laptop picture, ends audio and releases input. The game keeps running and
              the laptop stays paired.
            </p>
            <Actions className="ep-actions">
              <Button data-ep-focus onClick={stop} leading={<Icon name="close" />}>
                Stop sharing
              </Button>
            </Actions>
          </>
        ) : requested ? (
          <p>Decline to keep sharing off. The laptop stays paired and can ask again.</p>
        ) : (
          <p>Connect from the laptop to request a session.</p>
        )}
      </DevicePanel>
      {sharing ? (
        <Panel className="ep-aside">
          <Devices paired />
          <h2>{display}</h2>
          <p>
            Only this display is shared for the current session. Open the laptop view to see the simulated
            scene.
          </p>
          <Button variant="secondary" onClick={view}>
            View on laptop
          </Button>
        </Panel>
      ) : (
        <Panel className="ep-panel">
          <form
            className="ep-display grid gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              const data = new FormData(event.currentTarget);
              if (requested && display) approve(data.has("audio"), data.has("input"));
            }}
          >
            <h2>Share one display</h2>
            {!requested && (
              <p>
                Choose the display to offer. Sharing stays off until you approve a request from the laptop.
              </p>
            )}
            <Field className="ep-field" htmlFor="ep-display" label="Selected display">
              <select
                id="ep-display"
                value={display ?? ""}
                onChange={(e) =>
                  choose(
                    displays.find((item) => item === e.currentTarget.value && !missing.includes(item)) ??
                      null,
                  )
                }
              >
                <option value="" disabled>
                  Choose a display
                </option>
                {displays.map((item) => !missing.includes(item) && <option key={item}>{item}</option>)}
              </select>
            </Field>
            {!display && (
              <p>
                Select a new display before sharing.
                {missing.length === 2 && " Restore a display in Simulation controls."}
              </p>
            )}
            {requested && (
              <>
                <p>Approval applies only to this session on {pair.laptop}.</p>
                <div className="ep-checks flex flex-wrap items-center gap-x-5 gap-y-1">
                  <label>
                    <input type="checkbox" name="audio" /> Allow audio
                  </label>
                  <label>
                    <input type="checkbox" name="input" /> Allow input
                  </label>
                </div>
                <Button type="submit" className="justify-self-start" disabled={!display}>
                  Approve sharing
                </Button>
              </>
            )}
          </form>
        </Panel>
      )}
      <details className="ep-fixtures">
        <summary>Simulation controls</summary>
        <label>
          <input type="checkbox" checked={hold} onChange={(e) => setHold(e.target.checked)} /> Delay cleanup
          confirmation
        </label>
        {display && (
          <Button variant="secondary" onClick={lose}>
            Remove selected display
          </Button>
        )}
        {missing.length > 0 && (
          <Button variant="secondary" onClick={restore}>
            Restore displays
          </Button>
        )}
      </details>
    </PanelPair>
  );
}
