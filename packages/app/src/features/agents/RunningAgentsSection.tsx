import { formatAgentsSummary } from "./format";
import type { AgentsSnapshot } from "./types";

const MAX_ROWS = 5;
const UNKNOWN_LABEL = "Sin proyecto";

interface RunningAgentsSectionProps {
  data: AgentsSnapshot | null;
}

const headingStyle = {
  margin: "0 0 var(--space-xs)",
  fontSize: 11,
  fontWeight: 700,
  textTransform: "uppercase",
  letterSpacing: "0.06em",
  color: "var(--text-muted)",
} as const;

/**
 * Projects with active agents: Claude Code sessions currently `busy`
 * (running) or `waiting`, counted apart.
 * Renders nothing until the first snapshot arrives.
 */
export function RunningAgentsSection({ data }: RunningAgentsSectionProps) {
  if (data === null) return null;

  const rows = data.projects.slice(0, MAX_ROWS);
  const extra = data.projects.length - rows.length;

  return (
    <section aria-label="Agentes">
      <h2 style={headingStyle}>Agentes</h2>

      {!data.available ? (
        <p
          role="status"
          style={{
            margin: 0,
            fontSize: 12,
            color: "var(--text-muted)",
            fontStyle: "italic",
          }}
        >
          Sin datos
        </p>
      ) : (
        <>
          <p
            style={{
              margin: "0 0 var(--space-2xs)",
              fontSize: 12,
              color: "var(--text-muted)",
            }}
          >
            {formatAgentsSummary(data.running, data.waiting)}
          </p>
          {rows.length > 0 && (
            <div style={{ display: "flex", flexDirection: "column", gap: 1 }}>
              {rows.map((row) => {
                const label = row.project === "unknown" ? UNKNOWN_LABEL : row.project;
                return (
                  <div
                    key={row.project}
                    style={{
                      display: "flex",
                      alignItems: "baseline",
                      justifyContent: "space-between",
                      gap: "var(--space-xs)",
                      padding: "3px 0",
                      borderBottom: "1px solid var(--hairline)",
                    }}
                  >
                    <span
                      style={{
                        fontSize: 12,
                        color: "var(--text)",
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                        maxWidth: "75%",
                      }}
                      title={label}
                    >
                      {label}
                    </span>
                    <span
                      style={{
                        fontFamily: "var(--font-data)",
                        fontSize: 12,
                        color: "var(--text-muted)",
                        fontVariantNumeric: "tabular-nums",
                        flexShrink: 0,
                        display: "inline-flex",
                        alignItems: "baseline",
                        gap: "var(--space-2xs)",
                      }}
                    >
                      {row.running > 0 && <span>{row.running}</span>}
                      {row.running > 0 && row.waiting > 0 && <span aria-hidden="true">·</span>}
                      {row.waiting > 0 && (
                        <span style={{ fontSize: 11 }}>{`${row.waiting} esperando`}</span>
                      )}
                    </span>
                  </div>
                );
              })}
              {extra > 0 && (
                <span
                  style={{
                    fontSize: 11,
                    color: "var(--text-subtle)",
                    paddingTop: 3,
                  }}
                >
                  +{extra} {extra === 1 ? "proyecto más" : "proyectos más"}
                </span>
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}
