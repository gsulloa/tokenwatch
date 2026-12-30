import { describe, expect, it } from "vitest";
import { formatAgentsSummary } from "./format";

describe("formatAgentsSummary", () => {
  it("handles zero, one and many running", () => {
    expect(formatAgentsSummary(0, 0)).toBe("Ningún agente corriendo");
    expect(formatAgentsSummary(1, 0)).toBe("1 agente corriendo");
    expect(formatAgentsSummary(3, 0)).toBe("3 agentes corriendo");
  });

  it("adds waiting apart from running", () => {
    expect(formatAgentsSummary(3, 1)).toBe("3 agentes corriendo · 1 esperando");
    expect(formatAgentsSummary(1, 2)).toBe("1 agente corriendo · 2 esperando");
  });

  it("handles only waiting", () => {
    expect(formatAgentsSummary(0, 1)).toBe("1 agente esperando");
    expect(formatAgentsSummary(0, 2)).toBe("2 agentes esperando");
  });
});
