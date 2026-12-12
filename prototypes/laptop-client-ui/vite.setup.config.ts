import { readFileSync } from "node:fs";
import { defineConfig } from "vite";

const license = readFileSync(new URL("./node_modules/react/LICENSE", import.meta.url), "utf8").trim();

export default defineConfig({
  root: "src/setup",
  publicDir: false,
  esbuild: { legalComments: "inline" },
  build: {
    outDir: "../../dist-setup",
    emptyOutDir: true,
    modulePreload: false,
    rollupOptions: {
      output: {
        banner: `/*! React, React DOM and Scheduler\n${license}\n*/`,
        entryFileNames: "setup.js",
        assetFileNames: "setup.[ext]",
      },
    },
  },
});
