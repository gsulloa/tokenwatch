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
          waiting: 0,
          projects: [
            { project: "acme/app", running: 2, waiting: 0 },
            { project: "acme/api", running: 1, waiting: 0 },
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
      <RunningAgentsSection data={{ available: true, running: 0, waiting: 0, projects: [] }} />,
    );
    expect(screen.getByText("Ningún agente corriendo")).toBeInTheDocument();
  });

  it("shows 'Sin datos' when unavailable", () => {
    render(
      <RunningAgentsSection data={{ available: false, running: 0, waiting: 0, projects: [] }} />,
    );
    expect(screen.getByText("Sin datos")).toBeInTheDocument();
  });

  it("labels the unknown project as 'Sin proyecto'", () => {
    render(
      <RunningAgentsSection
        data={{
          available: true,
          running: 1,
          waiting: 0,
          projects: [{ project: "unknown", running: 1, waiting: 0 }],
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
      waiting: 0,
    }));
    render(<RunningAgentsSection data={{ available: true, running: 7, waiting: 0, projects }} />);
    expect(screen.getByText("p4")).toBeInTheDocument();
    expect(screen.queryByText("p5")).not.toBeInTheDocument();
    expect(screen.getByText("+2 proyectos más")).toBeInTheDocument();
  });

  it("shows waiting apart from running per project", () => {
    render(
      <RunningAgentsSection
        data={{
          available: true,
          running: 2,
          waiting: 2,
          projects: [
            { project: "acme/app", running: 2, waiting: 1 },
            { project: "acme/api", running: 0, waiting: 1 },
          ],
        }}
      />,
    );
    expect(screen.getByText("2 agentes corriendo · 2 esperando")).toBeInTheDocument();
    expect(screen.getByText("2")).toBeInTheDocument();
    expect(screen.getAllByText("1 esperando")).toHaveLength(2);
    expect(screen.queryByText("0")).not.toBeInTheDocument();
  });

  it("shows only waiting when nothing runs", () => {
    render(
      <RunningAgentsSection
        data={{
          available: true,
          running: 0,
          waiting: 1,
          projects: [{ project: "acme/app", running: 0, waiting: 1 }],
        }}
      />,
    );
    expect(screen.getByText("1 agente esperando")).toBeInTheDocument();
    expect(screen.getByText("1 esperando")).toBeInTheDocument();
    expect(screen.queryByText("Ningún agente corriendo")).not.toBeInTheDocument();
  });
});
