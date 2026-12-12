import { readFileSync } from "node:fs";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

function license(name: string) {
  return readFileSync(new URL(`./node_modules/${name}/LICENSE`, import.meta.url), "utf8").trim();
}

export default defineConfig({
  // Keep automatic utility detection within this isolated entry point.
  root: "src/setup",
  plugins: [tailwindcss()],
  publicDir: false,
  esbuild: { legalComments: "inline" },
  build: {
    outDir: "../../dist-setup",
    emptyOutDir: true,
    modulePreload: false,
    rollupOptions: {
      output: {
        banner: `/*! React, React DOM and Scheduler\n${license("react")}\n\nTailwind CSS\n${license("tailwindcss")}\n*/`,
        entryFileNames: "setup.js",
        assetFileNames: "setup.[ext]",
      },
    },
  },
});
