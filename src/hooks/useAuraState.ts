import { useCallback, useEffect, useState } from "react";
import type { DashboardSnapshot, OllamaStatus } from "../types/domain";
import { createBrowserPreviewSnapshot, ipc, isTauriRuntime } from "../services/ipc";
import { probeLocalOllama } from "../services/ollama";

export function useAuraState() {
  const desktopConnected = isTauriRuntime();
  const [snapshot, setSnapshot] = useState<DashboardSnapshot>(() =>
    createBrowserPreviewSnapshot()
  );
  const [loading, setLoading] = useState<boolean>(desktopConnected);
  const [checkingOllama, setCheckingOllama] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!desktopConnected) {
      setSnapshot(createBrowserPreviewSnapshot());
      setLoading(false);
      setError(null);
      return;
    }

    setLoading(true);
    setError(null);
    try {
      const next = await ipc.getDashboardSnapshot();
      setSnapshot(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load dashboard state.");
    } finally {
      setLoading(false);
    }
  }, [desktopConnected]);

  const refreshOllama = useCallback(
    async (endpointOverride?: string): Promise<OllamaStatus> => {
      setCheckingOllama(true);
      try {
        const status = await probeLocalOllama(
          endpointOverride ?? snapshot.settings.ollamaEndpoint
        );
        setSnapshot((prev) => ({ ...prev, ollama: status }));
        return status;
      } finally {
        setCheckingOllama(false);
      }
    },
    [snapshot.settings.ollamaEndpoint]
  );

  const toggleEmergencyStop = useCallback(async () => {
    const nextValue = !snapshot.agent.emergencyStopActive;
    if (!desktopConnected) {
      // Visual-only state in browser preview so users can verify UI behavior honestly.
      setSnapshot((prev) => ({
        ...prev,
        agent: {
          ...prev.agent,
          emergencyStopActive: nextValue,
          state: nextValue ? "halted" : "idle",
        },
      }));
      return;
    }

    try {
      await ipc.setEmergencyStop(nextValue);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to toggle emergency stop.");
    }
  }, [desktopConnected, refresh, snapshot.agent.emergencyStopActive]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return {
    desktopConnected,
    snapshot,
    loading,
    checkingOllama,
    error,
    setError,
    refresh,
    refreshOllama,
    toggleEmergencyStop,
  };
}
