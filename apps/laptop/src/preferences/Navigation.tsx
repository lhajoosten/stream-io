import { createContext, useContext, type ReactNode } from "react";
export type AccountTab = "Account" | "Security";
export const AccountSections = createContext<{
  flow: ReactNode;
  initial: AccountTab;
  settings: ReactNode;
} | null>(null);

export const AccountNavigation = createContext<{
  tab: AccountTab;
  change: (tab: AccountTab) => void;
} | null>(null);

const sections = {
  Account: "M8 8a4 4 0 1 1 8 0 4 4 0 0 1-8 0ZM4 21a8 8 0 0 1 16 0",
  Security: "M12 2 3 6v6q0 7 9 10 9-3 9-10V6ZM8 12l3 3 5-6",
  General: "M3 7h3m5 0h10M6 4h5v6H6ZM3 17h10m5 0h3m-8-3h5v6h-5Z",
  Streaming: "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2Zm6 4v8l6-4Z",
  Audio: "M3 9h4l5-4v14l-5-4H3ZM16 9a5 5 0 0 1 0 6M19 6a9 9 0 0 1 0 12",
  Input:
    "M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2Zm2 4h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M6 12h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M9 15h6",
  Appearance: "M12 2a10 10 0 0 0 0 20q4 0 2-4t4-4q5 0 3-6t-9-6ZM6 12h.5M9 7h.5M15 7h.5",
  Devices: "M8 16H4q-2 0-2-2V5q0-2 2-2h13q2 0 2 2v2M5 20h5m-2-4v4m5-10h9v11h-9Zm4 8h1",
  Diagnostics: "M2 12h5l4-9 4 18 3-9h4",
};
export type Section = keyof typeof sections;
const all = Object.keys(sections) as Section[];
const local = all.filter((name) => name !== "Account" && name !== "Security");

export function Navigation({ section, change }: { section: Section; change: (name: Section) => void }) {
  const names: Section[] = useContext(AccountSections) ? all : local;
  return (
    <>
      <div
        role="tablist"
        aria-label="Preferences"
        aria-orientation="vertical"
        className="grid content-start gap-1 rounded-2xl border border-line bg-panel p-2.5 max-[781px]:hidden forced-colors:border-[CanvasText]"
        onKeyDown={(event) => {
          const index = names.indexOf(section);
          const next = {
            ArrowDown: (index + 1) % names.length,
            ArrowUp: (index + names.length - 1) % names.length,
            Home: 0,
            End: names.length - 1,
          }[event.key];
          if (next === undefined) return;
          event.preventDefault();
          event.currentTarget.querySelectorAll<HTMLButtonElement>("button")[next]?.focus();
          change(names[next]!);
        }}
      >
        {names.map((name) => (
          <button
            className={`flex min-h-11.5 items-center gap-3 rounded-lg border border-transparent px-3.5 py-2.5 font-semibold text-muted after:ml-auto after:size-2 after:rotate-45 after:border-t-2 after:border-r-2 hover:bg-surface hover:text-foreground aria-selected:border-rim aria-selected:bg-selected aria-selected:text-accent forced-colors:aria-selected:border-2 forced-colors:aria-selected:border-[Highlight] ${names === all && name === "General" ? "relative mt-4 before:absolute before:inset-x-2 before:-top-[11px] before:border-t before:border-line" : ""}`}
            type="button"
            key={name}
            id={`pref-${name}`}
            role="tab"
            aria-controls="pref-body"
            aria-selected={section === name}
            tabIndex={section === name ? 0 : -1}
            onClick={() => change(name)}
          >
            <svg
              className="size-4.5 flex-none"
              aria-hidden="true"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.7"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d={sections[name]} />
            </svg>
            {name}
          </button>
        ))}
      </div>
      <select
        aria-label="Preferences section"
        className="pref-select hidden min-h-11.5 rounded-lg border border-line bg-panel p-2.5 font-semibold text-foreground focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus max-[781px]:block"
        value={section}
        onChange={(event) => change(event.target.value as Section)}
      >
        {names === all ? (
          <>
            <optgroup label="Profile">
              <option>Account</option>
              <option>Security</option>
            </optgroup>
            <optgroup label="This device">
              {local.map((name) => (
                <option key={name}>{name}</option>
              ))}
            </optgroup>
          </>
        ) : (
          local.map((name) => <option key={name}>{name}</option>)
        )}
      </select>
    </>
  );
}
