import { useCallback, useEffect, useState } from "react";
import { Activity, RefreshCw } from "lucide-react";
import type { ActivityEntry } from "../types/domain";
import { ipc } from "../services/ipc";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";
import { ErrorBanner } from "../components/ui/ErrorBanner";
import { Spinner } from "../components/ui/Spinner";

interface ActivityPageProps {
  desktopConnected: boolean;
}

export function ActivityPage({ desktopConnected }: ActivityPageProps) {
  const [entries, setEntries] = useState<ActivityEntry[]>([]);
  const [severityFilter, setSeverityFilter] = useState<string>("all");
  const [loading, setLoading] = useState(desktopConnected);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!desktopConnected) {
      setLoading(false);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const list = await ipc.listActivity(100);
      setEntries(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load activity log.");
    } finally {
      setLoading(false);
    }
  }, [desktopConnected]);

  useEffect(() => {
    void load();
  }, [load]);

  const filtered =
    severityFilter === "all"
      ? entries
      : entries.filter((e) => e.severity === severityFilter);

  return (
    <div className="space-y-5">
      {error ? <ErrorBanner message={error} onDismiss={() => setError(null)} /> : null}

      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">
              Execution &amp; Security Log
            </h2>
            <p className="text-xs text-[#7c9086]">
              Chronological audit trail stored locally in SQLite
            </p>
          </div>
          <div className="flex items-center gap-2">
            <select
              aria-label="Filter by severity"
              value={severityFilter}
              onChange={(e) => setSeverityFilter(e.target.value)}
              className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-2.5 py-1.5 text-xs text-[#dce5e0]"
            >
              <option value="all">All severities</option>
              <option value="info">Info</option>
              <option value="security">Security</option>
              <option value="warning">Warning</option>
              <option value="error">Error</option>
            </select>
            <button
              type="button"
              onClick={() => void load()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-[#223029] bg-[#111815] px-2.5 py-1.5 text-xs text-[#b7c7bf] hover:bg-[#18221e]"
            >
              <RefreshCw className="h-3.5 w-3.5" /> Refresh
            </button>
          </div>
        </div>

        {loading ? (
          <div className="py-6">
            <Spinner label="Loading activity log..." />
          </div>
        ) : filtered.length === 0 ? (
          <EmptyState
            icon={<Activity className="h-5 w-5" />}
            title="No matching activity entries"
            description={
              desktopConnected
                ? "Operations such as settings updates, tool permission changes, memories, and emergency stop events appear here."
                : "Activity history requires the Tauri desktop backend (`npm run tauri dev`)."
            }
          />
        ) : (
          <ul className="divide-y divide-[#18231e]">
            {filtered.map((entry) => (
              <li
                key={entry.id}
                className="flex flex-wrap items-start justify-between gap-3 py-3 text-xs"
              >
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono font-medium text-[#e6ece9]">
                      {entry.action}
                    </span>
                    <StatusBadge
                      label={entry.severity}
                      tone={
                        entry.severity === "security"
                          ? "amber"
                          : entry.severity === "error"
                            ? "red"
                            : "slate"
                      }
                    />
                    <span className="text-[11px] text-[#7c9086]">{entry.module}</span>
                  </div>
                  <p className="text-[#8fa198]">{entry.details}</p>
                </div>
                <div className="shrink-0 text-right">
                  <StatusBadge
                    label={entry.outcome}
                    tone={entry.outcome === "success" ? "emerald" : "amber"}
                  />
                  <p className="mt-1 font-mono text-[10px] text-[#667a70]">
                    {new Date(entry.createdAt).toLocaleString()}
                  </p>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
