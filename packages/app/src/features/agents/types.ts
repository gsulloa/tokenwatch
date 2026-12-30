/** Mirrors `agents::ProjectAgents` (camelCase). */
export interface ProjectAgents {
  project: string;
  running: number;
  waiting: number;
}

/** Mirrors `agents::AgentsSnapshot` (camelCase). */
export interface AgentsSnapshot {
  available: boolean;
  running: number;
  waiting: number;
  projects: ProjectAgents[];
}
