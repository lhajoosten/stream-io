import { useEffect, useRef, type ComponentPropsWithRef, type ReactNode } from "react";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { target, type Quality } from "./usePreferences";

const rowVariants = {
  inline: "gap-3",
  divided: "gap-3 border-0 border-t border-solid border-line pt-[18px]",
  account: "account-row gap-3.5 p-[18px]",
};

type SettingRowProps = ComponentPropsWithRef<"div"> & {
  variant?: keyof typeof rowVariants;
  leading?: ReactNode;
  label: ReactNode;
  action?: ReactNode;
};

export function SettingRow({
  variant = "inline",
  leading,
  label,
  action,
  children,
  className = "",
  ...props
}: SettingRowProps) {
  return (
    <div
      {...props}
      className={`pref-row flex flex-wrap items-center ${rowVariants[variant]} ${className}`.trim()}
      data-slot="setting-row"
      data-variant={variant}
    >
      {leading}
      <div
        data-slot="description"
        className={variant === "account" ? "flex-[1_1_160px]" : "flex-[1_1_230px]"}
      >
        <strong>{label}</strong>
        <p className="mt-1">{children}</p>
      </div>
      {action}
    </div>
  );
}

export function Setting({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div data-slot="setting" className="grid gap-1.5">
      <strong>{label}</strong>
      {children}
    </div>
  );
}

export function QualityRequest({
  quality,
  variant = "preferences",
  children,
}: {
  quality: Quality;
  variant?: "preferences" | "session";
  children?: ReactNode;
}) {
  return (
    <Setting
      label={`${variant === "session" ? "This session · " : ""}Requested · ${quality} · ${target(quality)}`}
    >
      <p>Actual resolution, frame rate and bitrate unavailable in this simulation.</p>
      {children}
    </Setting>
  );
}

export function Confirm({
  title,
  children,
  confirm,
  onConfirm,
  onClose,
}: {
  title: string;
  children: ReactNode;
  confirm: string;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (cancel.current) cancel.current.autofocus = true;
    ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      className="pref-confirm flex-col gap-4 open:flex"
      aria-labelledby="pref-confirm-title"
      aria-describedby="pref-confirm-copy"
      onKeyDown={(event) => {
        // Let the native dialog cancel without also closing the player menu.
        if (event.key === "Escape") event.stopPropagation();
      }}
      onClose={onClose}
    >
      <div
        className="overflow-auto overscroll-contain focus-visible:outline-3 focus-visible:outline-focus"
        tabIndex={0}
      >
        <h2 id="pref-confirm-title">{title}</h2>
        <div id="pref-confirm-copy" className="mt-4 pb-1">
          {children}
        </div>
      </div>
      <Actions className="shrink-0 justify-end">
        <Button ref={cancel} variant="secondary" onClick={() => ref.current?.close()}>
          Cancel
        </Button>
        <Button
          onClick={() => {
            ref.current?.close();
            onConfirm();
          }}
        >
          {confirm}
        </Button>
      </Actions>
    </dialog>
  );
}
