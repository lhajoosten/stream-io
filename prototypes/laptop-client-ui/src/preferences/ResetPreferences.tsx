import { useContext, useRef, useState } from "react";
import { Appearance } from "../ThemePicker";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { Confirm, SettingRow } from "./Setting";
import type { Preferences, Quality } from "./usePreferences";

type ResetProps = { prefs: Preferences } & (
  | { variant: "general"; laptop: boolean; paired: boolean }
  | { variant: "session"; current: Quality }
);

export function ResetPreferences(props: ResetProps) {
  const appearance = useContext(Appearance);
  const trigger = useRef<HTMLButtonElement>(null);
  const [preview, setPreview] = useState(false);
  const [restored, setRestored] = useState(false);
  if (!appearance) throw new Error("Missing appearance provider");

  const { prefs } = props;
  const laptop = props.variant === "session" || props.laptop;
  const paired = props.variant === "session" || props.paired;
  const device = laptop ? "Laptop" : "Gaming PC";
  const temporary = prefs.storageError || appearance.temporary;
  return (
    <>
      <SettingRow
        variant="divided"
        label="Restore defaults"
        action={
          <Button
            ref={trigger}
            variant="secondary"
            className={
              props.variant === "session" ? "min-h-11! px-3! py-2! max-[521px]:w-full" : "max-[521px]:w-full"
            }
            leading={<Icon name="retry" />}
            aria-haspopup="dialog"
            onClick={() => setPreview(true)}
          >
            Preview reset
          </Button>
        }
      >
        <span role="status">
          {restored
            ? temporary
              ? "Defaults applied here. Earlier choices may return on reload."
              : `${device} preferences restored.`
            : `Preview changes for this ${laptop ? "laptop" : "gaming PC"}. Pairing stays intact.`}
        </span>
      </SettingRow>
      {preview && (
        <Confirm
          title={`Reset ${device} preferences?`}
          confirm="Restore defaults"
          onClose={() => {
            setPreview(false);
            // Native dialog focus restoration skips scrolling, even if the menu reflowed.
            if (document.activeElement === trigger.current)
              trigger.current?.scrollIntoView({ block: "nearest" });
          }}
          onConfirm={() => {
            prefs.reset();
            appearance.reset();
            setRestored(true);
          }}
        >
          <ul className="my-3.5 list-disc ps-5 leading-relaxed">
            <li>Theme → Ocean Depths now</li>
            {laptop && <li>Playback → 70% volume, muted now</li>}
            {laptop && paired && <li>Streaming → Balanced at next start, saved preset cleared now</li>}
          </ul>
          {props.variant === "session" && (
            <p className="mb-2 text-muted">
              Simulated play continues with the same request ({props.current}) and audio output.
            </p>
          )}
          <p className="text-muted">Pairing, permissions and the other device’s settings stay unchanged.</p>
        </Confirm>
      )}
    </>
  );
}
