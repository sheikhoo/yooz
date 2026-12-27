import { describe, expect, it } from "vitest";
import { ApiClientError } from "./api";
import { isDisconnected, isStale } from "./query-state";

describe("query state", () => {
  it("detects disconnected API errors", () => {
    const error = new ApiClientError({
      message: "Management API is unreachable.",
      status: 0,
      code: "DISCONNECTED",
      requestId: "none",
      disconnected: true,
    });
    expect(isDisconnected(error)).toBe(true);
    expect(isDisconnected(new Error("nope"))).toBe(false);
  });

  it("treats a failed refresh with previous data as stale", () => {
    expect(isStale(true, true)).toBe(true);
    expect(isStale(true, false)).toBe(false);
    expect(isStale(false, true)).toBe(false);
  });
});
