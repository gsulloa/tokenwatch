import { useState, useEffect, useCallback } from "react";
import type { AgentsSnapshot } from "./types";

/**
 * Safely invoke a Tauri command. Returns null in non-Tauri environments.
 */
async function safeTauriInvoke<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T | null> {
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    return await invoke<T>(command, args);
  } catch {
    return null;
  }
}

/**
 * Safely listen to a Tauri event. Returns an unlisten function (no-op outside Tauri).
 */
async function safeTauriListen<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  try {
    const { listen } = await import("@tauri-apps/api/event");
    return await listen<T>(event, (e) => handler(e.payload));
  } catch {
    return () => {};
  }
}

interface UseRunningAgentsResult {
  data: AgentsSnapshot | null;
  loading: boolean;
  refresh: () => Promise<void>;
}

/**
 * Fetches running agents via `query_running_agents` and follows the
 * `agents-updated` event (emitted by the backend only when the snapshot changes).
 */
export function useRunningAgents(): UseRunningAgentsResult {
  const [data, setData] = useState<AgentsSnapshot | null>(null);
  const [loading, setLoading] = useState(false);

  const fetchData = useCallback(async () => {
    setLoading(true);
    try {
      const result = await safeTauriInvoke<AgentsSnapshot>(
        "query_running_agents",
      );
      if (result !== null) setData(result);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void fetchData();
  }, [fetchData]);

  useEffect(() => {
    let cancelled = false;
    let unlistenFn: (() => void) | null = null;

    void safeTauriListen<AgentsSnapshot>("agents-updated", (payload) => {
      if (payload) setData(payload);
    }).then((unlisten) => {
      if (cancelled) unlisten();
      else unlistenFn = unlisten;
    });

    return () => {
      cancelled = true;
      if (unlistenFn) unlistenFn();
    };
  }, []);

  return { data, loading, refresh: fetchData };
}
