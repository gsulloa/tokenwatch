import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useRunningAgents } from "./useRunningAgents";
import type { AgentsSnapshot } from "./types";

const invokeMock = vi.fn();
let handler: ((e: { payload: AgentsSnapshot }) => void) | null = null;

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name: string, cb: (e: { payload: AgentsSnapshot }) => void) => {
    handler = cb;
    return () => {};
  }),
}));

const snap = (running: number, waiting = 0): AgentsSnapshot => ({
  available: true,
  running,
  waiting,
  projects: running > 0 || waiting > 0 ? [{ project: "acme/app", running, waiting }] : [],
});

describe("useRunningAgents", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    handler = null;
  });

  it("fetches on mount and follows agents-updated", async () => {
    invokeMock.mockResolvedValue(snap(1));
    const { result } = renderHook(() => useRunningAgents());
    await waitFor(() => expect(result.current.data?.running).toBe(1));
    expect(invokeMock).toHaveBeenCalledWith("query_running_agents", undefined);

    await waitFor(() => expect(handler).not.toBeNull());
    act(() => handler?.({ payload: snap(2) }));
    expect(result.current.data?.running).toBe(2);
  });

  it("follows waiting-only changes", async () => {
    invokeMock.mockResolvedValue(snap(1, 0));
    const { result } = renderHook(() => useRunningAgents());
    await waitFor(() => expect(result.current.data?.running).toBe(1));
    await waitFor(() => expect(handler).not.toBeNull());
    act(() => handler?.({ payload: snap(1, 1) }));
    expect(result.current.data?.waiting).toBe(1);
  });

  it("keeps data null when invoke fails", async () => {
    invokeMock.mockRejectedValue(new Error("no tauri"));
    const { result } = renderHook(() => useRunningAgents());
    await waitFor(() => expect(invokeMock).toHaveBeenCalled());
    expect(result.current.data).toBeNull();
  });

  it("refresh re-invokes the command", async () => {
    invokeMock.mockResolvedValue(snap(0));
    const { result } = renderHook(() => useRunningAgents());
    await waitFor(() => expect(result.current.data).not.toBeNull());
    invokeMock.mockResolvedValue(snap(3));
    await act(async () => {
      await result.current.refresh();
    });
    expect(result.current.data?.running).toBe(3);
  });
});
