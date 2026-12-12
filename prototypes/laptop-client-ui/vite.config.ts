import { readFileSync } from "node:fs";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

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
    plugins: [tailwindcss()],
    esbuild: { legalComments: "inline" },
    build: {
      outDir: accounts ? "dist-accounts" : "dist",
      rollupOptions: { output: { banner } },
    },
  });
}

export default defineConfig(() => clientConfig("offline"));
