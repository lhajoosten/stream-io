import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, normalizePath } from "vite";

const root = new URL("./src-tauri/src/native/", import.meta.url);
const entry = normalizePath(fileURLToPath(new URL("session.css", root)));
const license = readFileSync(new URL("./node_modules/tailwindcss/LICENSE", import.meta.url), "utf8");

export default defineConfig({
  root: fileURLToPath(root),
  publicDir: false,
  plugins: [
    {
      name: "native-tailwind",
      resolveId(id) {
        if (id === "./session.css" || id === "session.css") return entry;
      },
      load(id) {
        if (id === entry) {
          return `/*! Tailwind CSS\n${license}*/\n@import "tailwindcss" source(none);\n@source "./index.html";`;
        }
      },
    },
    tailwindcss(),
  ],
  esbuild: { legalComments: "inline" },
  build: {
    outDir: "../../../dist-native",
    emptyOutDir: true,
    modulePreload: false,
    rollupOptions: { output: { assetFileNames: "session.[ext]" } },
  },
});
