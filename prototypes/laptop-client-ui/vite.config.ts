import { readFileSync } from "node:fs";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, normalizePath, type Plugin } from "vite";

// Give Tailwind a project-relative entry for resolving its config. Only the
// compiler directives live here. Tailwind supplies Preflight and all rules.
function utilityEntry(): Plugin {
  const entry = normalizePath(`${import.meta.dirname}/tailwind.css`);
  return {
    name: "client-tailwind-entry",
    resolveId(id) {
      if (id === "virtual:tailwind.css") return entry;
    },
    load(id) {
      if (id === entry) {
        return '@import "tailwindcss" source(none); @config "./tailwind.config.ts"; @source not "./src/setup";';
      }
    },
  };
}

function license(name: string) {
  return readFileSync(new URL(`./node_modules/${name}/LICENSE`, import.meta.url), "utf8").trim();
}

export function clientConfig(entry: "offline" | "accounts") {
  const accounts = entry === "accounts";
  // The host serves only the application assets. Keep full terms in the JS
  // banner and retain the original inline notices in both CSS and JS.
  const generator = accounts ? "\nQR Code generator in qrcode.react, Copyright (c) Project Nayuki." : "";
  const notices = [
    `React, React DOM and Scheduler${generator}\n${license("react")}`,
    `Tailwind CSS\n${license("tailwindcss")}`,
  ];
  if (accounts) notices.push(`qrcode.react\n${license("qrcode.react")}`);
  const banner = `/*!\n${notices.join("\n\n")}\n*/`;

  return defineConfig({
    plugins: [utilityEntry(), tailwindcss()],
    esbuild: { legalComments: "inline" },
    build: {
      outDir: accounts ? "dist-accounts" : "dist",
      rollupOptions: { output: { banner } },
    },
  });
}

export default defineConfig(() => clientConfig("offline"));
