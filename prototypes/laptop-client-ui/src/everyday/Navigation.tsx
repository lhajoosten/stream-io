import type { ReactNode } from "react";
import { Icon } from "../Icon";
import { ThemePicker } from "../ThemePicker";
import { Button } from "../ui/Button";
import { Brand } from "../ui/Screen";
import type { Role } from "./useRehearsal";

export function RehearsalHeader({ role }: { role: Role }) {
  return (
    <header className="topbar ep-topbar">
      <Brand />
      <span className="client">
        <Icon name={role === "host" ? "monitor" : "laptop"} /> {role === "host" ? "Gaming PC" : "Laptop"}
      </span>
      <span className="mode">
        <Icon name="offline" /> Simulation
      </span>
      <ThemePicker disabled={false} />
    </header>
  );
}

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
    <nav className="ep-nav flex flex-wrap items-center justify-between gap-2.5" aria-label="Rehearsal">
      <div className="ep-tabs flex flex-wrap items-center gap-1">
        <Button
          variant="quiet"
          aria-pressed={role === "laptop"}
          onClick={() => onSwitch("laptop")}
          leading={<Icon name="laptop" />}
        >
          Laptop
        </Button>
        <Button
          variant="quiet"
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
