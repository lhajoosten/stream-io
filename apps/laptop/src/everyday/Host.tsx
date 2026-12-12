import {
  RehearsalPair,
  SimulationControls,
  Checkbox,
  heading,
  actions,
  link,
  panel,
  sidePanel,
  select,
  description,
} from "./Layout";
import { Icon } from "../Icon";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { Panel } from "../ui/Panel";
import { DevicePanel, Stat } from "./DevicePanel";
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
    <RehearsalPair>
      <DevicePanel
        device="laptop"
        name={pair.laptop}
        status={status}
        description={<p className={description}>{sharing ? `Viewing ${display}` : "No display shared"}</p>}
        stats={
          <>
            <Stat label="Audio">{sharing && session.audio ? "Allowed" : "Off"}</Stat>
            <Stat label="Input">{sharing && session.input ? "Allowed" : "Off"}</Stat>
          </>
        }
        actions={
          <Actions className={actions}>
            {requested && (
              <Button variant="secondary" onClick={stop}>
                Decline
              </Button>
            )}
            <Button variant="link" className={`${link} -mx-2 justify-self-start`} onClick={revoke}>
              Revoke laptop access
            </Button>
          </Actions>
        }
      >
        {sharing ? (
          <>
            <p className={description}>
              Stopping clears the laptop picture, ends audio and releases input. The game keeps running and
              the laptop stays paired.
            </p>
            <Actions className={actions}>
              <Button data-ep-focus onClick={stop} leading={<Icon name="close" />}>
                Stop sharing
              </Button>
            </Actions>
          </>
        ) : requested ? (
          <p className={description}>
            Decline to keep sharing off. The laptop stays paired and can ask again.
          </p>
        ) : (
          <p className={description}>Connect from the laptop to request a session.</p>
        )}
      </DevicePanel>
      {sharing ? (
        <Panel className={sidePanel}>
          <Devices paired />
          <h2 className={heading}>{display}</h2>
          <p className={description}>
            Only this display is shared for the current session. Open the laptop view to see the simulated
            scene.
          </p>
          <Button variant="secondary" className="justify-self-start max-[521px]:w-full" onClick={view}>
            View on laptop
          </Button>
        </Panel>
      ) : (
        <Panel className={panel}>
          <form
            className="grid gap-4 max-[521px]:gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              const data = new FormData(event.currentTarget);
              if (requested && display) approve(data.has("audio"), data.has("input"));
            }}
          >
            <h2 className={heading}>Share one display</h2>
            {!requested && (
              <p className={description}>
                Choose the display to offer. Sharing stays off until you approve a request from the laptop.
              </p>
            )}
            <Field className="text-sm font-semibold" htmlFor="ep-display" label="Selected display">
              <select
                className={select}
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
              <p className={description}>
                Select a new display before sharing.
                {missing.length === 2 && " Restore a display in Simulation controls."}
              </p>
            )}
            {requested && (
              <>
                <p className={description}>Approval applies only to this session on {pair.laptop}.</p>
                <div className="flex flex-wrap items-center gap-x-5 gap-y-1 max-[521px]:gap-2">
                  <Checkbox name="audio">Allow audio</Checkbox>
                  <Checkbox name="input">Allow input</Checkbox>
                </div>
                <Button type="submit" className="justify-self-start max-[521px]:w-full" disabled={!display}>
                  Approve sharing
                </Button>
              </>
            )}
          </form>
        </Panel>
      )}
      <SimulationControls>
        <Checkbox checked={hold} onChange={(e) => setHold(e.target.checked)}>
          Delay cleanup confirmation
        </Checkbox>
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
      </SimulationControls>
    </RehearsalPair>
  );
}
