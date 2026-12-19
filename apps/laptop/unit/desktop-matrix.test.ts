import { describe, expect, it } from "vitest";
import matrix from "../../../tests/fixtures/desktop-profiles.json";
import { desktopStart, effectiveMbps, profiles, type Profile } from "../src/setup/desktop";

describe("desktop profile matrix", () => {
  it("matches the choices and generated actions for both roles and durations", () => {
    expect(Object.keys(profiles).sort()).toEqual(matrix.map(({ id }) => id).sort());
    for (const profile of Object.keys(profiles) as Profile[]) {
      const row = matrix.find(({ id }) => id === profile);
      if (!row) throw new Error(`Missing profile ${profile}`);
      expect(profiles[profile].fps).toBe(row.fps);
      expect(effectiveMbps(profile, "default")).toBe(row.mbps);
      const prefix = row.suffix ? `${row.suffix.slice(1).replaceAll("-", "_")}_` : "";
      for (const duration of ["1m", "5m", "15m", "60m"] as const) {
        for (const [bitrate, ratePrefix] of [
          ["default", ""],
          ["120", "b120_"],
          ["240", "b240_"],
        ] as const) {
          expect(
            desktopStart({
              role: "host",
              source: { index: 1, display: { number: 1, width: 2560, height: 1440 } },
              profile,
              duration,
              bitrate,
            }),
          ).toBe(`desktop_${ratePrefix}${prefix}${duration}_1`);
          expect(
            desktopStart({
              role: "laptop",
              source: undefined,
              profile,
              duration,
              bitrate,
            }),
          ).toBe(`desktop_${ratePrefix}${prefix}${duration}_0`);
        }
      }
    }
  });
});
