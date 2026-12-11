import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./Icon";

const themes = [
  { id: "ocean", name: "Ocean Depths", tone: "Dark" },
  { id: "arctic", name: "Arctic Bloom", tone: "Light" },
  { id: "sunset", name: "Sunset Drift", tone: "Dark" },
  { id: "mint", name: "Mint Breeze", tone: "Light" },
  { id: "system", name: "System", tone: "Auto" },
] as const;
type Theme = (typeof themes)[number];
const preferenceKey = "stream-io.theme";

function savedTheme() {
  try {
    const id = localStorage.getItem(preferenceKey);
    return themes.find((theme) => theme.id === id) ?? themes[0];
  } catch {
    return themes[0];
  }
}

function Swatch({ theme }: { theme: Theme }) {
  return theme.id === "system"
    ? <Icon name="monitor" />
    : <span aria-hidden="true" className="swatch" data-theme={theme.id} />;
}

export function ThemePicker({ disabled }: { disabled: boolean }) {
  const menu = useRef<HTMLDivElement>(null);
  const [selected, setSelected] = useState<Theme>(savedTheme);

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

  function choose(theme: Theme) {
    setSelected(theme);
    try {
      localStorage.setItem(preferenceKey, theme.id);
    } catch {
      // Storage can be blocked in a WebView. Keep the choice for this page.
    }
  }

  return (
    <div onBlur={({ currentTarget, relatedTarget }) => {
      if (relatedTarget && !currentTarget.contains(relatedTarget)) menu.current?.hidePopover();
    }}>
      <button type="button" className="theme-trigger" disabled={disabled}
        popoverTarget="themes" aria-label={`Theme: ${selected.name}`}>
        <Swatch theme={selected} />
        <span className="theme-name">{selected.name}</span>
        <Icon name="down" />
      </button>
      <div id="themes" ref={menu} popover="auto">
        <fieldset>
          <legend>Theme</legend>
          {themes.map((theme) => (
            <label key={theme.id}>
              <input className="sr-only" type="radio" name="theme" checked={selected === theme}
                // Let the browser focus the current choice on every popover open.
                ref={(radio) => { if (radio) radio.autofocus = selected === theme; }}
                onChange={() => choose(theme)} aria-label={theme.name} />
              <Swatch theme={theme} />
              {theme.name}
              <small>{theme.tone}</small>
              {selected === theme && <Icon name="check" />}
            </label>
          ))}
        </fieldset>
      </div>
    </div>
  );
}
