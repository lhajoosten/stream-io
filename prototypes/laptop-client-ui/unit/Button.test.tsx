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
});
