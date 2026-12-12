import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, normalizePath } from "vite";

const root = new URL("./src/accounts/", import.meta.url);
const entry = normalizePath(fileURLToPath(new URL("./tailwind.css", import.meta.url)));

function license(name: string) {
  return readFileSync(new URL(`./node_modules/${name}/LICENSE`, import.meta.url), "utf8").trim();
}

const banner = `/*!
React, React DOM and Scheduler
QR Code generator in qrcode.react, Copyright (c) Project Nayuki.
${license("react")}

Tailwind CSS
${license("tailwindcss")}

qrcode.react
${license("qrcode.react")}
*/`;

export default defineConfig({
  root: fileURLToPath(root),
  plugins: [
    {
      name: "account-tailwind",
      resolveId(id) {
        if (id === "virtual:tailwind.css") return entry;
      },
      load(id) {
        if (id === entry) {
          return '@import "tailwindcss" source(none); @config "./tailwind.config.ts"; @source "./src"; @source not "./src/setup";';
        }
      },
    },
    tailwindcss(),
  ],
  publicDir: false,
  esbuild: { legalComments: "inline" },
  build: {
    outDir: "../../dist-accounts",
    emptyOutDir: true,
    rollupOptions: { output: { banner } },
  },
});
