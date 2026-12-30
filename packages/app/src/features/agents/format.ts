/** Summary line for the running-agents section. */
export function formatRunningAgents(n: number): string {
  if (n <= 0) return "Ningún agente corriendo";
  if (n === 1) return "1 agente corriendo";
  return `${n} agentes corriendo`;
}
