import { useCallback, useEffect, useState } from "react";
import { Lock, Wrench } from "lucide-react";
import type { AutonomyMode, RiskLevel, ToolRegistryEntry } from "../types/domain";
import { ipc } from "../services/ipc";
import { ImplementationBadge, StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";
import { ErrorBanner } from "../components/ui/ErrorBanner";
import { Spinner } from "../components/ui/Spinner";

interface ToolsPageProps {
  desktopConnected: boolean;
}

const RISK_LABEL: Record<RiskLevel, { text: string; tone: "emerald" | "amber" | "red" }> = {
  read_only: { text: "Read-only", tone: "emerald" },
  modify_local: { text: "Modify local", tone: "amber" },
  destructive: { text: "Destructive", tone: "red" },
  external_comm: { text: "External comm", tone: "red" },
  system_sensitive: { text: "System sensitive", tone: "red" },
};

export function ToolsPage({ desktopConnected }: ToolsPageProps) {
  const [tools, setTools] = useState<ToolRegistryEntry[]>([]);
  const [loading, setLoading] = useState(desktopConnected);
  const [error, setError] = useState<string | null>(null);

  const loadTools = useCallback(async () => {
    if (!desktopConnected) {
      setLoading(false);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const list = await ipc.listTools();
      setTools(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load tool registry.");
    } finally {
      setLoading(false);
    }
  }, [desktopConnected]);

  useEffect(() => {
    void loadTools();
  }, [loadTools]);

  async function updateTool(
    tool: ToolRegistryEntry,
    patch: Partial<{
      enabled: boolean;
      requiresApproval: boolean;
      maxAutonomyMode: AutonomyMode;
    }>
  ) {
    setError(null);
    try {
      const updated = await ipc.updateToolPermission({
        toolId: tool.id,
        enabled: patch.enabled ?? tool.enabled,
        requiresApproval: patch.requiresApproval ?? tool.requiresApproval,
        maxAutonomyMode: patch.maxAutonomyMode ?? tool.maxAutonomyMode,
      });
      setTools(updated);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to update tool permission.");
    }
  }

  return (
    <div className="space-y-5">
      {error ? <ErrorBanner message={error} onDismiss={() => setError(null)} /> : null}

      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">
              Tool Registry &amp; Permission Matrix
            </h2>
            <p className="text-xs text-[#7c9086]">
              Permissions are enforced in Rust outside the LLM. High-risk tools always require approval.
            </p>
          </div>
          {loading ? <Spinner label="Loading tools..." /> : null}
        </div>

        {tools.length === 0 ? (
          <EmptyState
            icon={<Wrench className="h-5 w-5" />}
            title="Tool registry requires desktop backend"
            description={
              desktopConnected
                ? "No tools registered."
                : "Launch AURA with `npm run tauri dev` to inspect and configure SQLite-backed tool permissions."
            }
          />
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-[#1d2a24] text-[11px] uppercase tracking-wider text-[#6f8379]">
                <tr>
                  <th className="py-2.5 pr-4 font-medium">Tool</th>
                  <th className="py-2.5 pr-4 font-medium">Risk</th>
                  <th className="py-2.5 pr-4 font-medium">Status</th>
                  <th className="py-2.5 pr-4 font-medium">Enabled</th>
                  <th className="py-2.5 pr-4 font-medium">Approval</th>
                  <th className="py-2.5 font-medium">Max Mode</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[#18231e]">
                {tools.map((tool) => {
                  const risk = RISK_LABEL[tool.risk];
                  return (
                    <tr key={tool.id} className="align-top">
                      <td className="py-3 pr-4">
                        <p className="font-medium text-[#e6ece9]">{tool.name}</p>
                        <p className="font-mono text-[10px] text-[#6d8278]">{tool.id}</p>
                        <p className="mt-1 max-w-md text-[11px] text-[#83978d]">
                          {tool.description}
                        </p>
                      </td>
                      <td className="py-3 pr-4">
                        <StatusBadge label={risk.text} tone={risk.tone} />
                      </td>
                      <td className="py-3 pr-4">
                        <ImplementationBadge status={tool.status} />
                      </td>
                      <td className="py-3 pr-4">
                        <input
                          type="checkbox"
                          aria-label={`Enable ${tool.name}`}
                          checked={tool.enabled}
                          onChange={(e) =>
                            void updateTool(tool, { enabled: e.target.checked })
                          }
                          className="h-4 w-4 accent-emerald-500"
                        />
                      </td>
                      <td className="py-3 pr-4">
                        {tool.lockedApproval ? (
                          <span className="inline-flex items-center gap-1 text-[11px] text-amber-300">
                            <Lock className="h-3 w-3" /> Locked ON
                          </span>
                        ) : (
                          <input
                            type="checkbox"
                            aria-label={`Require approval for ${tool.name}`}
                            checked={tool.requiresApproval}
                            onChange={(e) =>
                              void updateTool(tool, {
                                requiresApproval: e.target.checked,
                              })
                            }
                            className="h-4 w-4 accent-emerald-500"
                          />
                        )}
                      </td>
                      <td className="py-3">
                        <select
                          aria-label={`Max autonomy mode for ${tool.name}`}
                          value={tool.maxAutonomyMode}
                          onChange={(e) =>
                            void updateTool(tool, {
                              maxAutonomyMode: e.target.value as AutonomyMode,
                            })
                          }
                          className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-2 py-1 font-mono text-[11px] text-[#dce5e0]"
                        >
                          <option value="ASK">ASK</option>
                          <option value="ASSIST">ASSIST</option>
                          <option value="AUTONOMOUS">AUTONOMOUS</option>
                        </select>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </div>
  );
}
