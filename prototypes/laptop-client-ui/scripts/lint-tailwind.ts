import { execFile } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { promisify } from "node:util";

// Oxlint handles JSX and imports. Also cover static pages and markup embedded in Rust.
export function hasCustomStyles(file: string, source: string) {
  if (/\.(css|s[ac]ss|less|styl(us)?|pcss|postcss|xss|wxss|qss)$/i.test(file)) return true;
  if (file === "src-tauri/src/native/index.html")
    source = source.replace('<link rel="stylesheet" href="session.css">', "");
  const markup = /<style\b|<[a-z][^>]*\s(style\s*=|rel\s*=\s*["']?stylesheet\b)/i;
  const dom = /\.style\b|\.cssText\b|\.insertRule\b|\b(createElement|setAttribute)\(\s*["']style["']/;
  return markup.test(source) || dom.test(source);
}

if (import.meta.main) {
  const args = ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "."];
  const { stdout } = await promisify(execFile)("git", args);
  for (const file of stdout.split("\0")) {
    // Browser tests emulate zoom and the lint tests contain invalid examples.
    if (file === "scripts/lint-tailwind.ts" || file === "unit/tailwind.test.ts") continue;
    if (!existsSync(file) || /^(tests|setup-tests|mock-account-tests)\/.*\.spec\.ts$/.test(file)) continue;
    const source = /\.([cm]?[jt]sx?|html?|xhtml|svg|rs|vue|svelte|astro)$/i.test(file)
      ? readFileSync(file, "utf8")
      : "";
    if (hasCustomStyles(file, source)) {
      console.error(`${file}: Use static Tailwind utilities (see STYLE_GUIDE.md).`);
      process.exitCode = 1;
    }
  }
}
