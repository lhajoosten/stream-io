import { execFile } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { promisify } from "node:util";
import ts from "typescript";

const stylesheet = /\.(?:css|s[ac]ss|less|styl(?:us)?|pcss|postcss|xss|wxss|qss)(?:[?#].*)?$/i;
const styleLibrary =
  /^(?:styled-components|@emotion\/|@stitches\/|@vanilla-extract\/|styled-jsx|@linaria\/|goober|jss\b)/;
const script = /\.[cm]?[jt]sx?$/i;
const markup = /\.(?:html?|xhtml|svg|vue|svelte|astro)$/i;
const rust = /\.rs$/i;
// Browser tests may emulate zoom. Unit tests include intentionally invalid sources.
const testFile =
  /^(?:(?:tests|mock-account-tests|setup-tests|unit)\/.*\.(?:spec|test)\.tsx?|account-tests\/journey\.js)$/;

function checkMarkup(source: string, file: string) {
  // Attribute boundaries matter: ignore data-style and quoted accessibility copy.
  const html = source.replace(/<!--[\s\S]*?-->/g, "");
  for (const [tag, name] of html.matchAll(/<([a-z][\w:-]*)\b(?:[^>"']|"[^"]*"|'[^']*')*>/gi)) {
    if (name?.toLowerCase() === "style") return "style element";
    const attributes = new Map<string, string>();
    for (const [, key, quoted, single, bare] of tag.matchAll(
      /\s+([^\s=/>]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g,
    )) {
      attributes.set(key!.toLowerCase(), quoted ?? single ?? bare ?? "");
    }
    if (attributes.has("style")) return "inline style attribute";
    if (name?.toLowerCase() === "link" && /\bstylesheet\b/i.test(attributes.get("rel") ?? "")) {
      if (file !== "src-tauri/src/native/index.html" || attributes.get("href") !== "session.css")
        return "stylesheet link outside the native Tailwind entry";
    }
    for (const [key, value] of attributes) {
      if (key.startsWith("on") && checkScript("handler.js", value)) return "style in an event handler";
    }
  }
  for (const [, body] of html.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script\s*>/gi)) {
    if (body && checkScript("inline.js", body)) return "style in an inline script";
  }
}

// Only build directives belong in the Vite virtual entries. Check the entire
// literal so a rule appended to a legitimate import cannot ride along with it.
function checkLiteral(value: string) {
  if (/<[a-z]/i.test(value)) {
    const problem = checkMarkup(value, "");
    if (problem) return problem;
  }
  if (
    /(?<![\w.+-])@(?:import|source|config|apply|tailwind|layer|theme|utility|custom-variant|plugin|reference)\b/i.test(
      value,
    )
  ) {
    const remaining = value
      .replace(/\/\*![\s\S]*?\*\//g, "")
      .replace(/@import\s+["']tailwindcss["'](?:\s+source\(none\))?\s*;/g, "")
      .replace(/@(?:source(?:\s+not)?|config)\s+["'][^"'{};]+["']\s*;/g, "");
    if (remaining.trim()) return "authored CSS directive or rule";
  }
  // Check both forms. Comments can separate tokens, and a license banner
  // must not conceal rules that would otherwise be detected.
  const rule = /[^\s{]\s*\{\s*(?:[\w-]+\s*:|@)|@(?:keyframes|font-face|media|supports|container)\b[^{}]*\{/i;
  if (rule.test(value) || rule.test(value.replace(/\/\*[\s\S]*?\*\//g, " "))) return "embedded CSS rule";
}

const styleMember =
  /^(?:style|cssText|attributeStyleMap|styleSheets?|adoptedStyleSheets|insertRule|addRule|replaceSync|addStyleTag|dangerouslySetInnerHTML)$/i;
const styleApi = /^(?:createElement(?:NS)?|setAttribute(?:NS)?|createAttribute(?:NS)?|jsx|jsxs)$/;

// Fold literal fragments in DOM method arguments and property names. Keep unknown values
// unknown so dynamic data and ordinary copy do not count as styles.
function literal(node: ts.Node | undefined): string | undefined {
  if (!node) return;
  if (ts.isStringLiteralLike(node)) return node.text;
  if (ts.isJsxExpression(node) || ts.isAsExpression(node) || ts.isParenthesizedExpression(node))
    return literal(node.expression);
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    const left = literal(node.left);
    const right = literal(node.right);
    if (left !== undefined && right !== undefined) return left + right;
  }
}

// Resolve only direct const names in this block. Do not infer values across
// function boundaries, through mutable bindings or from unrelated scopes.
function staticName(node: ts.Node | undefined) {
  if (!node || !ts.isIdentifier(node)) return literal(node);
  const scope = ts.findAncestor(
    node,
    (ancestor) => ts.isBlock(ancestor) || ts.isSourceFile(ancestor) || ts.isFunctionLike(ancestor),
  );
  if (!scope || ts.isFunctionLike(scope)) return;
  for (const statement of scope.statements) {
    if (statement.pos >= node.pos) break;
    if (!ts.isVariableStatement(statement) || !(statement.declarationList.flags & ts.NodeFlags.Const))
      continue;
    for (const declaration of statement.declarationList.declarations) {
      if (ts.isIdentifier(declaration.name) && declaration.name.text === node.text)
        return literal(declaration.initializer);
    }
  }
}

function checkScript(file: string, source: string) {
  const tree = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);

  function visit(node: ts.Node): string | undefined {
    if (ts.isJsxSelfClosingElement(node) || ts.isJsxOpeningElement(node)) {
      const tag = ts.isJsxNamespacedName(node.tagName) ? node.tagName.name.text : node.tagName.getText();
      if (tag === "style") return "style element";
      if (
        tag === "link" &&
        node.attributes.properties.some((prop) => {
          if (!ts.isJsxAttribute(prop) || prop.name.getText() !== "rel") return false;
          const rel = literal(prop.initializer);
          return rel === undefined || /\bstylesheet\b/i.test(rel);
        })
      )
        return "stylesheet link";
    }
    if (ts.isJsxAttribute(node) || ts.isPropertyAssignment(node) || ts.isShorthandPropertyAssignment(node)) {
      const key = ts.isComputedPropertyName(node.name)
        ? staticName(node.name.expression)
        : ts.isIdentifier(node.name)
          ? node.name.text
          : (literal(node.name) ?? node.name.getText());
      if (key && /^(?:style|css|dangerouslySetInnerHTML)$/i.test(key)) {
        const owner = node.parent.parent;
        const intlOption =
          key === "style" &&
          (ts.isNewExpression(owner) || ts.isCallExpression(owner)) &&
          /^Intl\.(?:NumberFormat|ListFormat|RelativeTimeFormat|DurationFormat|DisplayNames)$/.test(
            owner.expression.getText(),
          );
        if (!intlOption) return "style or HTML injection prop";
      }
    }
    if (ts.isBindingElement(node) && styleMember.test((node.propertyName ?? node.name).getText()))
      return "destructured style API";
    if (ts.isPropertyAccessExpression(node) && styleMember.test(node.name.text)) return "runtime style API";
    if (ts.isElementAccessExpression(node) && styleMember.test(staticName(node.argumentExpression) ?? ""))
      return "runtime style API";
    if (ts.isIdentifier(node) && node.text === "CSSStyleSheet") return "constructed stylesheet";
    if (ts.isCallExpression(node)) {
      const method = ts.isPropertyAccessExpression(node.expression)
        ? node.expression.name.text
        : ts.isElementAccessExpression(node.expression)
          ? (literal(node.expression.argumentExpression) ?? "")
          : node.expression.getText();
      if (styleApi.test(method)) {
        const name = staticName(node.arguments[method.endsWith("NS") ? 1 : 0]);
        if (name && /^(?:style|link)$/i.test(name)) return "runtime style injection";
      }
      if (method === "eval" && node.arguments[0]) {
        const code = literal(node.arguments[0]);
        if (code && checkScript("embedded.js", code)) return "style in an embedded script";
      }
      if (
        /^(?:css|styled|createGlobalStyle|injectGlobal|addBase|addComponents|addUtilities|matchUtilities)$/.test(
          method,
        )
      )
        return "custom style generator";
    }
    if (
      ts.isTaggedTemplateExpression(node) &&
      /^(?:css|styled|createGlobalStyle|injectGlobal|keyframes)\b/.test(node.tag.getText())
    )
      return "CSS-in-JS template";
    if (ts.isBinaryExpression(node)) {
      const value = literal(node);
      if (value) return checkLiteral(value);
    }
    if (ts.isStringLiteralLike(node) || ts.isTemplateExpression(node)) {
      const value = ts.isTemplateExpression(node)
        ? node.head.text + node.templateSpans.map((span) => "x" + span.literal.text).join("")
        : node.text;
      const parent = node.parent;
      if (
        ts.isImportDeclaration(parent) ||
        ts.isExportDeclaration(parent) ||
        (ts.isCallExpression(parent) && /^(?:import|require)$/.test(parent.expression.getText()))
      ) {
        if (
          styleLibrary.test(value) ||
          (stylesheet.test(value) && !["virtual:tailwind.css", "tailwindcss/index.css"].includes(value))
        )
          return "non-Tailwind style import";
      }
      const problem = checkLiteral(value);
      if (problem) return problem;
    }
    return ts.forEachChild(node, visit);
  }
  return visit(tree);
}

export function checkTailwind(file: string, source: string): string | undefined {
  if (stylesheet.test(file)) return "stylesheet file";
  if (/^dist(?:-[^/]+)?\//.test(file)) return "generated build output";
  if (markup.test(file)) return checkMarkup(source, file);
  if (rust.test(file)) {
    // Examine Rust string literals (including raw strings), not Win32 style flags
    // or references to generated CSS assets served by include_bytes!.
    for (const [literal, , raw, escaped] of source.matchAll(/r(#*)"([\s\S]*?)"\1|"((?:\\.|[^"\\])*)"/g)) {
      const value = raw ?? escaped?.replace(/\\"/g, '"') ?? literal;
      const problem = checkLiteral(value);
      if (problem) return problem;
      if (
        /\b(?:style|cssText|adoptedStyleSheets|insertRule|CSSStyleSheet|setAttribute|createElement|replaceSync)\b/i.test(
          value,
        ) &&
        checkScript("embedded.js", value)
      )
        return "style in an embedded script";
    }
  }
  if (script.test(file) && !testFile.test(file) && file !== "scripts/lint-tailwind.ts")
    return checkScript(file, source);
}

if (import.meta.main) {
  // Include new, untracked sources as well as forced additions of ignored output.
  const { stdout } = await promisify(execFile)(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "."],
    { encoding: "utf8" },
  );
  if (!stdout) throw new Error("Tailwind lint must run in the UI checkout");
  for (const file of stdout.split("\0")) {
    if (!file || !existsSync(file)) continue;
    const source =
      script.test(file) || markup.test(file) || rust.test(file) ? readFileSync(file, "utf8") : "";
    const problem = checkTailwind(file, source);
    if (problem) {
      console.error(`${file}: ${problem}. Use static Tailwind utilities (see STYLE_GUIDE.md).`);
      process.exitCode = 1;
    }
  }
}
