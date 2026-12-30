import { expect, test } from "vitest";
import { fittedSize, gain, inverseTransform, pose, sourceOffset, textState } from "./eval";
import golden from "./golden.json";
import type { Clip } from "./types";

test("preview evaluates clips exactly like the renderer", () => {
  const c = golden.clip as unknown as Clip;
  for (const s of golden.samples) {
    const p = pose(c, s.t);
    for (const k of ["x", "y", "scale", "rotation", "opacity"] as const) expect(p[k]).toBeCloseTo(s.pose[k], 6);
    expect(gain(c, s.t)).toBeCloseTo(s.gain, 6);
    expect(Math.abs(sourceOffset(c, s.t) - s.source)).toBeLessThanOrEqual(1);
    expect(textState(c, s.t)).toBe(s.text_state);
    const [w, h] = fittedSize(1920, 1080, 800, 600, "cover");
    inverseTransform(1920, 1080, w, h, p).forEach((r, i) => r.forEach((v, j) => expect(v).toBeCloseTo(s.m[i][j], 6)));
  }
});
