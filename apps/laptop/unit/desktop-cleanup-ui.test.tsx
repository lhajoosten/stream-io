import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import cases from "../../../tests/fixtures/desktop-transitions.json";
import { useSetup } from "../src/setup/bridge";
import { Desktop } from "../src/setup/DesktopHome";
import { TestSeries } from "../src/setup/TestSeries";
import { readDesktop } from "../src/setup/desktop";

vi.mock("../src/setup/bridge", () => ({ useSetup: vi.fn(), bridge: undefined }));

function renderCleanup(role: "host" | "laptop", series: boolean) {
  const name = `${role} ${series ? "series" : "manual"} after cleanup`;
  const row = cases.find((entry) => entry.name === name);
  if (!row) throw new Error(name);
  const action = series ? (role === "host" ? "desktop_allow_0" : "desktop_test_120") : "desktop_trial_0";
  const profile = series ? "1440p120" : "1080p";
  expect(row).toMatchObject({ role, command: action, profile, listing: false });
  const session = readDesktop(row.reply, {
    action,
    role,
    duration: "trial",
    listing: false,
    profile,
  });
  vi.mocked(useSetup).mockReturnValue({ session, request: vi.fn() });
  return series
    ? renderToStaticMarkup(<TestSeries role={role} back={() => {}} />)
    : renderToStaticMarkup(
        <Desktop
          role={role}
          collect={false}
          setCollect={() => {}}
          adapter={0}
          changing={false}
          controls={null}
          motion={() => {}}
          back={() => {}}
        />,
      );
}

describe("cleanup controls", () => {
  it.each(["host", "laptop"] as const)("does not offer manual or series restart on the %s", (role) => {
    const manual = renderCleanup(role, false);
    expect(manual).toContain("Cleanup unconfirmed");
    expect(manual).not.toContain("Back to home");
    expect(manual).not.toContain("Share desktop");
    expect(manual).not.toContain("Watch desktop");
    const series = renderCleanup(role, true);
    expect(series).toContain("reopen Stream I/O before testing again");
    expect(series).not.toContain("Allow laptop tests");
    expect(series).not.toContain("Run at");
    expect(series).not.toContain("Repeat at");
    expect(series).not.toContain("Back to home");
  });
});
