import { readFileSync } from "node:fs";
import { mergeConfig } from "vite";
import base from "./vite.config";

function license(name: string) {
  return readFileSync(new URL("./node_modules/" + name + "/LICENSE", import.meta.url), "utf8").trim();
}

// Keep the notices in served JS, including the MIT QR encoder bundled in qrcode.react.
const notices = `/*!
React, React DOM, Scheduler and the QR Code generator in qrcode.react
QR Code generator copyright (c) Project Nayuki.
${license("react")}

qrcode.react
${license("qrcode.react")}
*/`;

export default mergeConfig(base, {
  esbuild: { legalComments: "inline" },
  build: {
    outDir: "dist-accounts",
    rollupOptions: { output: { banner: notices } },
  },
});
