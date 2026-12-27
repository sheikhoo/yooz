import { describe, expect, it } from "vitest";
import { metricLabel } from "./api";

describe("metricLabel", () => {
  it("does not invent values for missing metrics", () => {
    expect(metricLabel(null)).toBe("Unavailable");
    expect(metricLabel(undefined)).toBe("Unavailable");
  });

  it("renders known numeric values", () => {
    expect(metricLabel(12, "%")).toBe("12%");
  });
});
