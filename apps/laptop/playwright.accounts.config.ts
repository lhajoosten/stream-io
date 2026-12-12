import { defineConfig } from "@playwright/test";

const baseURL = "http://127.0.0.1:4186";
const executablePath = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE;

export default defineConfig({
  testDir: "./mock-account-tests",
  use: {
    baseURL,
    browserName: "chromium",
    launchOptions: executablePath ? { executablePath } : {},
  },
  webServer: {
    command: "npm run preview:accounts -- --port 4186 --strictPort",
    url: baseURL,
    reuseExistingServer: false,
  },
});
