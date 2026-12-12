import { heading, kicker, panel } from "./Layout";
import type { ReactNode } from "react";
import { Icon } from "../Icon";
import { Panel } from "../ui/Panel";

export function Stat({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex-1 basis-36 max-[521px]:basis-28">
      <dt className="text-[13px] leading-normal text-muted">{label}</dt>
      <dd className="mt-1 font-semibold">{children}</dd>
    </div>
  );
}

type Props = {
  device: "monitor" | "laptop";
  name: string;
  status: string;
  description: ReactNode;
  stats: ReactNode;
  children: ReactNode;
  actions: ReactNode;
  fullWidth?: boolean;
};

export function DevicePanel({
  device,
  name,
  status,
  description,
  stats,
  children,
  actions,
  fullWidth,
}: Props) {
  return (
    <Panel
      className={fullWidth ? `${panel} col-span-full` : panel}
      header={
        <>
          <span className={kicker}>{status}</span>
          <div data-slot="device" className="flex items-center gap-3.5">
            <span className="grid size-11 flex-none place-items-center rounded-lg bg-surface text-accent *:size-6 max-[1121px]:h-9 max-[1121px]:w-8.5 max-[1121px]:*:size-5">
              <Icon name={device} />
            </span>
            <div>
              <h2 className={heading}>{name}</h2>
              {description}
            </div>
          </div>
          <dl data-slot="stats" className="flex flex-wrap gap-3 border-y border-line py-4">
            {stats}
          </dl>
        </>
      }
      footer={actions}
    >
      {children}
    </Panel>
  );
}
