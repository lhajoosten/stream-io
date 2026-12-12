import { defineConfig } from "@playwright/test";

const baseURL = "http://127.0.0.1:4191";
const executablePath = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE;

export default defineConfig({
  testDir: "./setup-tests",
  use: {
    baseURL,
    browserName: "chromium",
    launchOptions: executablePath ? { executablePath } : {},
  },
  webServer: {
    command: "npm run preview -- --config vite.setup.config.ts --port 4191 --strictPort",
    url: baseURL,
    reuseExistingServer: false,
  },
});
