import { createContext, useContext, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { Button } from "./ui/Button";

const themes = [
  { id: "ocean", name: "Ocean Depths", tone: "Dark" },
  { id: "arctic", name: "Arctic Bloom", tone: "Light" },
  { id: "sunset", name: "Sunset Drift", tone: "Dark" },
  { id: "mint", name: "Mint Breeze", tone: "Light" },
  { id: "system", name: "System", tone: "Auto" },
] as const;
type Theme = (typeof themes)[number];
function savedTheme(preferenceKey: string) {
  try {
    const id = localStorage.getItem(preferenceKey);
    return themes.find((theme) => theme.id === id) ?? themes[0];
  } catch {
    return themes[0];
  }
}

function Swatch({ theme }: { theme: Theme }) {
  return theme.id === "system" ? (
    <span data-slot="system" className="inline-flex">
      <Icon name="monitor" />
    </span>
  ) : (
    <span aria-hidden="true" className="swatch" data-theme={theme.id} />
  );
}

export function useAppearance(role: "laptop" | "host") {
  const preferenceKey = role === "laptop" ? "stream-io.theme" : "stream-io.host-theme";
  const [selected, setSelected] = useState<Theme>(() => savedTheme(preferenceKey));
  const [temporary, setTemporary] = useState(false);

  function choose(theme: Theme) {
    setSelected(theme);
    try {
      localStorage.setItem(preferenceKey, theme.id);
      setTemporary(false);
    } catch {
      setTemporary(true);
    }
  }

  return { selected, choose, temporary, reset: () => choose(themes[0]) };
}

export const Appearance = createContext<ReturnType<typeof useAppearance> | null>(null);

export function ThemePicker({ disabled }: { disabled: boolean }) {
  const menu = useRef<HTMLDivElement>(null);
  const appearance = useContext(Appearance);
  if (!appearance) throw new Error("Missing appearance provider");
  const { selected, choose } = appearance;

  useLayoutEffect(() => {
    const system = window.matchMedia("(prefers-color-scheme: light)");
    function apply() {
      const auto = system.matches ? "arctic" : "ocean";
      document.documentElement.dataset.theme = selected.id === "system" ? auto : selected.id;
    }
    apply();
    if (selected.id !== "system") return;
    system.addEventListener("change", apply);
    return () => system.removeEventListener("change", apply);
  }, [selected]);

  return (
    <div
      onBlur={({ currentTarget, relatedTarget }) => {
        if (relatedTarget && !currentTarget.contains(relatedTarget)) menu.current?.hidePopover();
      }}
    >
      <Button
        variant="quiet"
        leading={<Swatch theme={selected} />}
        trailing={<Icon name="down" />}
        className="theme-trigger"
        disabled={disabled}
        popoverTarget="themes"
        aria-label={`Theme: ${selected.name}`}
      >
        <span className="theme-name">{selected.name}</span>
      </Button>
      <div id="themes" ref={menu} popover="auto">
        <fieldset>
          <legend>Theme</legend>
          {themes.map((theme) => (
            <label key={theme.id}>
              <input
                className="sr-only"
                type="radio"
                name="theme"
                checked={selected === theme}
                // Let the browser focus the current choice on every popover open.
                ref={(radio) => {
                  if (radio) radio.autofocus = selected === theme;
                }}
                onChange={() => choose(theme)}
                aria-label={theme.name}
              />
              <Swatch theme={theme} />
              {theme.name}
              <small>{theme.tone}</small>
              {selected === theme && (
                <span data-slot="check" className="ml-auto inline-flex text-accent">
                  <Icon name="check" />
                </span>
              )}
            </label>
          ))}
        </fieldset>
      </div>
    </div>
  );
}
