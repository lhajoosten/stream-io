import type { ReactNode } from "react";
import { Icon } from "../Icon";
import { ThemePicker } from "../ThemePicker";
import { Button } from "../ui/Button";
import { Brand } from "../ui/Screen";
import type { Role } from "./useRehearsal";

export function RehearsalHeader({ role }: { role: Role }) {
  return (
    <header className="topbar flex min-h-20 items-center gap-5 border-b border-line max-[781px]:min-h-16 max-[781px]:gap-3 max-[521px]:gap-x-1.5">
      <Brand />
      <span className="flex items-center gap-2 border-l border-line pl-5 text-sm font-medium text-muted max-[781px]:hidden">
        <Icon name={role === "host" ? "monitor" : "laptop"} /> {role === "host" ? "Gaming PC" : "Laptop"}
      </span>
      <span className="ml-auto flex items-center gap-2 text-sm font-medium text-muted max-[781px]:gap-1.5 max-[781px]:text-xs max-[361px]:*:hidden">
        <Icon name="offline" /> Simulation
      </span>
      <ThemePicker disabled={false} />
    </header>
  );
}

const roleButton =
  "flex min-h-11 items-center gap-2.5 rounded-lg px-4 py-2 text-sm font-semibold hover:bg-surface aria-pressed:bg-selected aria-pressed:text-accent max-[521px]:flex-1 max-[521px]:justify-center max-[521px]:gap-1.5 max-[521px]:px-1 max-[521px]:text-[13px] max-[361px]:*:hidden forced-colors:aria-pressed:outline-2 forced-colors:aria-pressed:outline-[Highlight] forced-colors:aria-pressed:-outline-offset-3 forced-colors:focus-visible:outline-offset-2";

export function RoleNavigation({
  role,
  onSwitch,
  children,
}: {
  role: Role;
  onSwitch: (role: Role) => void;
  children: ReactNode;
}) {
  return (
    <nav
      className="flex flex-wrap items-center justify-between gap-2.5 max-[521px]:gap-0"
      aria-label="Rehearsal"
    >
      <div className="flex flex-wrap items-center gap-1 rounded-xl border border-line bg-panel p-1 max-[521px]:w-full">
        <Button
          variant="quiet"
          className={roleButton}
          aria-pressed={role === "laptop"}
          onClick={() => onSwitch("laptop")}
          leading={<Icon name="laptop" />}
        >
          Laptop
        </Button>
        <Button
          variant="quiet"
          className={roleButton}
          aria-pressed={role === "host"}
          onClick={() => onSwitch("host")}
          leading={<Icon name="monitor" />}
        >
          Host center
        </Button>
      </div>
      {children}
    </nav>
  );
}
