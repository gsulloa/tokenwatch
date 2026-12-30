/** Summary line for the agents section (running and waiting apart). */
export function formatAgentsSummary(running: number, waiting: number): string {
  if (waiting <= 0) {
    if (running <= 0) return "Ningún agente corriendo";
    if (running === 1) return "1 agente corriendo";
    return `${running} agentes corriendo`;
  }
  if (running <= 0) {
    return waiting === 1 ? "1 agente esperando" : `${waiting} agentes esperando`;
  }
  const runningText = running === 1 ? "1 agente corriendo" : `${running} agentes corriendo`;
  return `${runningText} · ${waiting} esperando`;
}
