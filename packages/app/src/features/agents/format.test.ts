import { describe, expect, it } from "vitest";
import { formatRunningAgents } from "./format";

describe("formatRunningAgents", () => {
  it("handles zero, one and many", () => {
    expect(formatRunningAgents(0)).toBe("Ningún agente corriendo");
    expect(formatRunningAgents(1)).toBe("1 agente corriendo");
    expect(formatRunningAgents(3)).toBe("3 agentes corriendo");
  });
});
