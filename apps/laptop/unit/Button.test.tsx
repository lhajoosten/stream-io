import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Button } from "../src/ui/Button";

describe("Button", () => {
  it("avoids accidental form submission and preserves disabled controls", () => {
    const markup = renderToStaticMarkup(<Button disabled>Wait</Button>);
    expect(markup).toContain('type="button"');
    expect(markup).toContain('disabled=""');
  });

  it("preserves explicit form semantics, accessible names and slot order", () => {
    const markup = renderToStaticMarkup(
      <Button type="submit" variant="secondary" aria-label="Save changes" leading="Before" trailing="After">
        Save
      </Button>,
    );
    expect(markup).toContain('type="submit"');
    expect(markup).toContain('aria-label="Save changes"');
    expect(markup).toContain('data-variant="secondary"');
    expect(markup).toMatch(/Before.*>Save<.*After/);
  });

  it("keeps slot content and accessible names when the control has no visible text", () => {
    const markup = renderToStaticMarkup(
      <Button
        variant="plain"
        aria-label="Theme"
        leading={<span aria-hidden="true">Swatch</span>}
        popoverTarget="themes"
      />,
    );
    expect(markup).toContain('aria-label="Theme"');
    expect(markup).toContain('data-slot="leading"');
    expect(markup).toContain('popoverTarget="themes"');
    expect(markup).not.toContain('data-slot="trailing"');
  });

  it.each(["default", "compact", "account", "custom"] as const)(
    "consumes %s sizing without leaking an invalid attribute onto the native button",
    (size) => {
      const markup = renderToStaticMarkup(
        <Button size={size} type="submit" className="self-end" disabled>
          Submit
        </Button>,
      );
      expect(markup).toContain('type="submit"');
      expect(markup).toContain('disabled=""');
      expect(markup).toContain("self-end");
      expect(markup).not.toContain(" size=");
    },
  );
});
