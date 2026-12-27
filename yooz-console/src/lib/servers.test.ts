import { describe, expect, it } from "vitest";
import { normalizeManagementUrl } from "./servers";

describe("normalizeManagementUrl", () => {
  it("requires HTTPS for remote management URLs", () => {
    expect(() => normalizeManagementUrl("http://mgmt.example:9090")).toThrow(/HTTPS/);
  });

  it("allows loopback HTTP for local test servers", () => {
    expect(normalizeManagementUrl("http://127.0.0.1:9091")).toBe(
      "http://127.0.0.1:9091/api/v1",
    );
  });

  it("keeps an explicit API path", () => {
    expect(normalizeManagementUrl("https://mgmt.example/api/v1")).toBe(
      "https://mgmt.example/api/v1",
    );
  });

  it("rejects credentials in the URL", () => {
    expect(() => normalizeManagementUrl("https://user:pass@mgmt.example")).toThrow(
      /credentials/,
    );
  });

  it("rejects protocol-relative URLs", () => {
    expect(() => normalizeManagementUrl("//mgmt.example/api/v1")).toThrow(/absolute/);
  });
});
