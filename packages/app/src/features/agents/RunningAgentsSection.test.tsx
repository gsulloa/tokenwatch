import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { RunningAgentsSection } from "./RunningAgentsSection";

describe("RunningAgentsSection", () => {
  it("renders nothing while data is null", () => {
    const { container } = render(<RunningAgentsSection data={null} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("lists projects with counts", () => {
    render(
      <RunningAgentsSection
        data={{
          available: true,
          running: 3,
          projects: [
            { project: "acme/app", running: 2 },
            { project: "acme/api", running: 1 },
          ],
        }}
      />,
    );
    expect(screen.getByText("3 agentes corriendo")).toBeInTheDocument();
    expect(screen.getByText("acme/app")).toBeInTheDocument();
    expect(screen.getByText("2")).toBeInTheDocument();
    expect(screen.getByText("acme/api")).toBeInTheDocument();
  });

  it("shows the zero state", () => {
    render(
      <RunningAgentsSection
        data={{ available: true, running: 0, projects: [] }}
      />,
    );
    expect(screen.getByText("Ningún agente corriendo")).toBeInTheDocument();
  });

  it("shows 'Sin datos' when unavailable", () => {
    render(
      <RunningAgentsSection
        data={{ available: false, running: 0, projects: [] }}
      />,
    );
    expect(screen.getByText("Sin datos")).toBeInTheDocument();
  });

  it("labels the unknown project as 'Sin proyecto'", () => {
    render(
      <RunningAgentsSection
        data={{
          available: true,
          running: 1,
          projects: [{ project: "unknown", running: 1 }],
        }}
      />,
    );
    expect(screen.getByText("Sin proyecto")).toBeInTheDocument();
    expect(screen.queryByText("unknown")).not.toBeInTheDocument();
  });

  it("caps at 5 rows and shows the overflow", () => {
    const projects = Array.from({ length: 7 }, (_, i) => ({
      project: `p${i}`,
      running: 1,
    }));
    render(
      <RunningAgentsSection
        data={{ available: true, running: 7, projects }}
      />,
    );
    expect(screen.getByText("p4")).toBeInTheDocument();
    expect(screen.queryByText("p5")).not.toBeInTheDocument();
    expect(screen.getByText("+2 proyectos más")).toBeInTheDocument();
  });
});
