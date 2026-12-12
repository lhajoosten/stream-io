import type { ReactNode } from "react";
import { Icon } from "../Icon";
import { Panel } from "../ui/Panel";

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
      className={fullWidth ? "ep-panel col-span-full" : "ep-panel"}
      header={
        <>
          <span className="ep-kicker">{status}</span>
          <div data-slot="device" className="flex items-center gap-3.5">
            <span className="host-icon">
              <Icon name={device} />
            </span>
            <div>
              <h2>{name}</h2>
              {description}
            </div>
          </div>
          <dl data-slot="stats" className="ep-stats flex flex-wrap gap-3 py-4">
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
