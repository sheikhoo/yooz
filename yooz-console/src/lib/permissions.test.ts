import { describe, expect, it } from "vitest";
import { canAdmin, canDeploy, canOperate } from "./permissions";

describe("server-scoped permissions", () => {
  it("keeps viewers read-only", () => {
    expect(canOperate("VIEWER")).toBe(false);
    expect(canDeploy("VIEWER")).toBe(false);
  });

  it("lets operators manage lifecycle without deploying", () => {
    expect(canOperate("OPERATOR")).toBe(true);
    expect(canDeploy("OPERATOR")).toBe(false);
  });

  it("limits audit access to administrators", () => {
    expect(canAdmin("DEVELOPER")).toBe(false);
    expect(canAdmin("ADMINISTRATOR")).toBe(true);
  });
});
