import type { Config } from "tailwindcss";

// Complete class names live with the components, including the palette utilities
// in ThemePicker. Offline and accounts use the same local build-time scan.
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: { sans: ['"Segoe UI"', "system-ui", "sans-serif"] },
      colors: {
        canvas: "var(--canvas)",
        panel: "var(--panel)",
        surface: "var(--surface)",
        line: "var(--line)",
        foreground: "var(--text)",
        muted: "var(--muted)",
        accent: "var(--accent)",
        "on-accent": "var(--on-accent)",
        focus: "var(--focus)",
        available: "var(--available)",
        rim: "var(--rim)",
        hover: "var(--hover)",
        selected: "var(--selected)",
        forest: "var(--forest)",
        light: "var(--light)",
        horizon: "var(--horizon)",
        glow: "var(--glow)",
        sun: "var(--sun)",
        shore: "var(--shore)",
        peaks: "var(--peaks)",
        ridge: "var(--ridge)",
        "sky-art": "var(--sky)",
        zenith: "var(--zenith)",
      },
      boxShadow: {
        panel: "0 16px 36px var(--shadow)",
        picker: "0 16px 48px var(--shadow)",
      },
    },
  },
} satisfies Config;
