import { defineConfig } from "@playwright/test";
import local from "./playwright.config";

const baseURL = "http://127.0.0.1:4186";

export default defineConfig({
  testDir: "./mock-account-tests",
  use: { ...local.use, baseURL },
  webServer: {
    command: "npm run preview -- --outDir dist-accounts --port 4186 --strictPort",
    url: baseURL,
    reuseExistingServer: false,
  },
});
