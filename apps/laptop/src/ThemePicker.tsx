import { createContext, useContext, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { Button } from "./ui/Button";

const themes = [
  {
    id: "ocean",
    name: "Ocean Depths",
    tone: "Dark",
    palette:
      "scheme-dark [--canvas:#08111e] [--panel:#101e2d] [--surface:#17283b] [--line:#27394b] " +
      "[--text:#f3f8fc] [--muted:#a6b8cb] [--accent:#56d9c6] [--on-accent:#052329] " +
      "[--focus:#d7f9ee] [--available:#60e7ad] [--shadow:#03081155] " +
      "[--zenith:#06244a] [--sky:#007f8b] [--horizon:#d7f9ee] [--glow:#56d9c6] [--light:#d7f9ee] " +
      "[--sun:#fff5cd] [--peaks:#288993] [--ridge:#13536b] [--shore:#0c3450] [--forest:#061c32]",
    swatch: "[--swatch:linear-gradient(135deg,#d7f9ee,#56d9c6,#007f8b,#06244a)]",
  },
  {
    id: "arctic",
    name: "Arctic Bloom",
    tone: "Light",
    palette:
      "scheme-light [--canvas:#f1f5fe] [--panel:#fff] [--surface:#e6edfe] [--line:#d3ddf0] " +
      "[--text:#132449] [--muted:#506180] [--accent:#2355df] [--on-accent:#fff] " +
      "[--focus:#163db0] [--available:#08785f] [--shadow:#223b771a] " +
      "[--zenith:#384eb6] [--sky:#2861ff] [--horizon:#e6fbff] [--glow:#7ee6ff] [--light:#c9a6ff] " +
      "[--sun:#fff2ff] [--peaks:#7979c7] [--ridge:#4156aa] [--shore:#253b82] [--forest:#122457]",
    swatch: "[--swatch:linear-gradient(135deg,#e6fbff,#7ee6ff,#2861ff,#c9a6ff)]",
  },
  {
    id: "sunset",
    name: "Sunset Drift",
    tone: "Dark",
    palette:
      "scheme-dark [--canvas:#1b101c] [--panel:#291a2b] [--surface:#3b263c] [--line:#50344a] " +
      "[--text:#fff6f1] [--muted:#cdb3c2] [--accent:#ffa978] [--on-accent:#38172a] " +
      "[--focus:#ffd8b4] [--available:#7fe6ba] [--shadow:#11031255] " +
      "[--zenith:#4b2145] [--sky:#c0809b] [--horizon:#ffd8b4] [--glow:#e76a3c] [--light:#ffd8b4] " +
      "[--sun:#fff6cb] [--peaks:#a1556e] [--ridge:#69335e] [--shore:#462043] [--forest:#270f2c]",
    swatch: "[--swatch:linear-gradient(135deg,#ffd8b4,#e76a3c,#c0809b,#4b2145)]",
  },
  {
    id: "mint",
    name: "Mint Breeze",
    tone: "Light",
    palette:
      "scheme-light [--canvas:#f1faf6] [--panel:#fff] [--surface:#e0f6ec] [--line:#c4dfd5] " +
      "[--text:#143b33] [--muted:#46665e] [--accent:#087456] [--on-accent:#fff] " +
      "[--focus:#02583c] [--available:#087456] [--shadow:#053c2e1a] " +
      "[--zenith:#0b6257] [--sky:#0e8f6e] [--horizon:#e8fff1] [--glow:#3ed3a4] [--light:#b8f2d6] " +
      "[--sun:#fffbd9] [--peaks:#3e9a80] [--ridge:#1c6b5b] [--shore:#124e46] [--forest:#0a332e]",
    swatch: "[--swatch:linear-gradient(135deg,#e8fff1,#b8f2d6,#3ed3a4,#0e8f6e)]",
  },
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

function Swatch({ theme, overlay = false }: { theme: Theme; overlay?: boolean }) {
  return theme.id === "system" ? (
    <span data-slot="system" className="inline-flex">
      <Icon name="monitor" className="h-4.5 w-5.5" />
    </span>
  ) : (
    <span
      aria-hidden="true"
      className={`swatch size-5.5 flex-none rounded-full bg-(image:--swatch) forced-color-adjust-none ${theme.swatch} ${overlay ? "outline outline-white/60" : ""}`}
      data-theme={theme.id}
    />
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

// Keep palette changes independent of the picker being mounted, including
// startup, role changes and screens where the header is temporarily hidden.
export function useDocumentTheme(selected: Theme) {
  useLayoutEffect(() => {
    const system = window.matchMedia("(prefers-color-scheme: light)");
    const root = document.documentElement;
    let applied: string[] = [];
    function apply() {
      const auto = system.matches ? themes[1] : themes[0];
      const theme = selected.id === "system" ? auto : selected;
      root.classList.remove(...applied);
      applied = [...theme.palette.split(" "), theme.swatch];
      root.classList.add(...applied);
      root.dataset.theme = theme.id;
    }
    apply();
    if (selected.id === "system") system.addEventListener("change", apply);
    return () => {
      if (selected.id === "system") system.removeEventListener("change", apply);
      root.classList.remove(...applied);
      delete root.dataset.theme;
    };
  }, [selected]);
}

type PickerProps = {
  disabled: boolean;
  variant?: "default" | "overlay";
  triggerClassName?: string;
  menuClassName?: string;
};

const trigger =
  "min-h-10.5 gap-2.5 rounded-[10px] border border-line bg-panel px-3 py-2 text-sm/[normal] font-semibold text-foreground [anchor-name:--picker] " +
  "enabled:hover:border-rim has-[+:popover-open]:border-rim disabled:text-muted forced-colors:border-[ButtonText] " +
  "max-[521px]:min-h-9.5 max-[521px]:gap-1.5 max-[521px]:px-2.25 max-[521px]:py-1.5";
const placement =
  "m-auto max-h-[75dvh] supports-[top:anchor(bottom)]:m-0 supports-[top:anchor(bottom)]:[position-anchor:--picker] supports-[top:anchor(bottom)]:[inset:calc(anchor(bottom)+10px)_anchor(right)_auto_auto]";

export function ThemePicker({
  disabled,
  variant = "default",
  triggerClassName = "",
  menuClassName = "",
}: PickerProps) {
  const menu = useRef<HTMLDivElement>(null);
  const appearance = useContext(Appearance);
  if (!appearance) throw new Error("Missing appearance provider");
  const { selected, choose } = appearance;
  const overlay = variant === "overlay";

  return (
    <div
      onBlur={({ currentTarget, relatedTarget }) => {
        if (relatedTarget && !currentTarget.contains(relatedTarget)) menu.current?.hidePopover();
      }}
    >
      <Button
        variant="plain"
        leading={<Swatch theme={selected} overlay={overlay} />}
        trailing={overlay ? null : <Icon name="down" className="h-4.5 w-4 text-muted" />}
        className={`theme-trigger flex items-center ${overlay ? "" : trigger} ${triggerClassName}`}
        disabled={disabled}
        popoverTarget="themes"
        aria-label={`Theme: ${selected.name}`}
      >
        {!overlay && (
          <span className="theme-name max-[521px]:hidden @max-[521px]/entry:hidden">{selected.name}</span>
        )}
      </Button>
      <div
        id="themes"
        ref={menu}
        popover="auto"
        className={`w-[min(280px,100%-32px)] rounded-[14px] border border-line bg-panel p-3 text-foreground shadow-picker forced-colors:border-[ButtonText] ${overlay ? "" : placement} ${menuClassName}`}
      >
        <fieldset className="min-w-0">
          <legend className="px-2.5 pt-1 pb-2.5 text-[13px] text-muted">Theme</legend>
          {themes.map((theme) => (
            <label
              key={theme.id}
              className="flex min-h-11.5 cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm/[normal] font-semibold hover:bg-surface has-checked:bg-selected has-focus-visible:outline-3 has-focus-visible:outline-offset-3 has-focus-visible:outline-focus forced-colors:has-checked:outline-2 forced-colors:has-checked:outline-[Highlight]"
            >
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
              <small className="text-xs/[normal] font-medium text-muted">{theme.tone}</small>
              {selected === theme && (
                <span data-slot="check" className="ml-auto inline-flex text-accent">
                  <Icon name="check" className="size-4.5 forced-colors:stroke-[ButtonText]" />
                </span>
              )}
            </label>
          ))}
        </fieldset>
      </div>
    </div>
  );
}
