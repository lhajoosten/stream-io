import { defineConfig } from "vitest/config";

export default defineConfig({
  test: { include: ["tests/windows-shell/audit.test.ts"] },
});
