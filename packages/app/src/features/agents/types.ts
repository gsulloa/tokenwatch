/** Mirrors `agents::ProjectAgents` (camelCase). */
export interface ProjectAgents {
  project: string;
  running: number;
}

/** Mirrors `agents::AgentsSnapshot` (camelCase). */
export interface AgentsSnapshot {
  available: boolean;
  running: number;
  projects: ProjectAgents[];
}
