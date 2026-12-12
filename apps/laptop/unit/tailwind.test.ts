import { expect, test } from "vitest";
import { hasCustomStyles } from "../scripts/lint-tailwind";

test.each([
  ["src/local.css", ""],
  ["public/theme.module.SCSS", ""],
  ["index.html", '<link rel="stylesheet" href="other.css">'],
  ["src/icon.svg", '<path style="fill:red" />'],
  ["src-tauri/src/page.rs", 'let page = r#"<style>p { color:red }</style>"#;'],
  ["src/page.ts", 'node.style.color = "red"'],
])("rejects custom styles in %s", (file, source) => {
  expect(hasCustomStyles(file, source)).toBe(true);
});

test.each([
  ["src/page.tsx", '<p className="text-red-500" data-style="note" />'],
  ["src-tauri/src/native/index.html", '<link rel="stylesheet" href="session.css">'],
])("allows Tailwind in %s", (file, source) => {
  expect(hasCustomStyles(file, source)).toBe(false);
});
