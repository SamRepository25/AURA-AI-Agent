import { useEffect, useState } from "react";
import {
  Activity,
  ArrowRight,
  Brain,
  CheckSquare,
  Cpu,
  FolderLock,
  ShieldAlert,
  ShieldCheck,
  WifiOff,
} from "lucide-react";
import type { DashboardSnapshot, NavSection, ResourceSnapshot } from "../types/domain";
import { ImplementationBadge, StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";
import { ipc } from "../services/ipc";

interface HomePageProps {
  snapshot: DashboardSnapshot;
  desktopConnected: boolean;
  onNavigate: (section: NavSection) => void;
  onProbeOllama: () => void;
}

export function HomePage({
  snapshot,
  desktopConnected,
  onNavigate,
  onProbeOllama,
}: HomePageProps) {
  const { agent, settings, ollama, recentActivity } = snapshot;
  const [resources, setResources] = useState<ResourceSnapshot | null>(null);
  const [resourceError, setResourceError] = useState<string | null>(null);

  useEffect(() => {
    if (!desktopConnected) return;
    let active = true;
    void ipc.getSystemResources().then((value) => {
      if (active) setResources(value);
    }).catch((err) => {
      if (active) setResourceError(err instanceof Error ? err.message : "System resource snapshot unavailable.");
    });
    return () => { active = false; };
  }, [desktopConnected]);

  const formatBytes = (value: number | null) => value === null ? "Not reported" : `${(value / (1024 ** 3)).toFixed(1)} GB`;
  const formatCpuTime = (value: number | null) => value === null ? "Not reported" : `${(value / 10_000_000 / 3600).toFixed(1)} h`;

  return (
    <div className="space-y-6">
      {!desktopConnected ? (
        <div className="flex items-start gap-3 rounded-xl border border-amber-500/25 bg-amber-500/8 px-4 py-3 text-xs text-amber-200">
          <WifiOff className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
          <div className="space-y-0.5">
            <p className="font-medium">Browser preview mode — Rust backend disconnected</p>
            <p className="text-amber-200/80">
              No simulated backend data is being displayed. Launch AURA via{" "}
              <code className="rounded bg-black/30 px-1.5 py-0.5 font-mono">
                npm run tauri dev
              </code>{" "}
              to activate SQLite storage, local Ollama probes, and tool permission controls.
            </p>
          </div>
        </div>
      ) : null}

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <Card className="flex flex-col justify-between gap-3">
          <div className="flex items-center justify-between">
            <span className="text-xs text-[#82968c]">AURA Status</span>
            {agent.emergencyStopActive ? (
              <ShieldAlert className="h-4 w-4 text-red-400" />
            ) : (
              <ShieldCheck className="h-4 w-4 text-emerald-400" />
            )}
          </div>
          <div>
            <p className="text-lg font-semibold capitalize text-[#eff4f1]">
              {agent.emergencyStopActive ? "Halted" : agent.state}
            </p>
            <p className="mt-0.5 text-[11px] text-[#7c9086]">{agent.milestone}</p>
          </div>
        </Card>

        <Card className="flex flex-col justify-between gap-3">
          <div className="flex items-center justify-between">
            <span className="text-xs text-[#82968c]">Selected AI Model</span>
            <Cpu className="h-4 w-4 text-emerald-400/90" />
          </div>
          <div>
            <p className="truncate font-mono text-base font-semibold text-[#eff4f1]">
              {settings.selectedModel || "None selected"}
            </p>
            <p className="mt-0.5 text-[11px] text-[#7c9086]">
              {ollama.reachable
                ? `${ollama.models.length} local model(s) detected`
                : "Ollama unreachable"}
            </p>
          </div>
        </Card>

        <Card className="flex flex-col justify-between gap-3">
          <div className="flex items-center justify-between">
            <span className="text-xs text-[#82968c]">Autonomy Mode</span>
            <StatusBadge
              label={settings.autonomyMode}
              tone={settings.autonomyMode === "AUTONOMOUS" ? "amber" : "emerald"}
            />
          </div>
          <div>
            <p className="text-sm font-medium text-[#dce5e0]">
              {settings.autonomyMode === "ASK"
                ? "Read & plan only"
                : settings.autonomyMode === "ASSIST"
                  ? "Approve before action"
                  : "Permitted tasks only"}
            </p>
            <p className="mt-0.5 text-[11px] text-[#7c9086]">
              Destructive actions always prompt
            </p>
          </div>
        </Card>

        <Card className="flex flex-col justify-between gap-3">
          <div className="flex items-center justify-between">
            <span className="text-xs text-[#82968c]">Pending Approvals</span>
            <FolderLock className="h-4 w-4 text-amber-400/80" />
          </div>
          <div className="flex items-end justify-between">
            <div>
              <p className="text-2xl font-semibold tabular-nums text-[#eff4f1]">
                {snapshot.pendingApprovalsCount}
              </p>
              <p className="mt-0.5 text-[11px] text-[#7c9086]">
                {snapshot.activeTasksCount} active task(s)
              </p>
            </div>
            <button
              type="button"
              onClick={() => onNavigate("tasks")}
              className="inline-flex items-center gap-1 text-[11px] text-emerald-400 transition hover:text-emerald-300"
            >
              Tasks <ArrowRight className="h-3 w-3" />
            </button>
          </div>
        </Card>
      </div>

      <Card>
        <div className="mb-3 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">Windows Resource Snapshot</h2>
            <p className="text-[11px] text-[#7c9086]">Read-only OS counters · sampled on dashboard load</p>
          </div>
          <StatusBadge label={resources ? "Snapshot available" : "Checking"} tone={resources ? "emerald" : "slate"} />
        </div>
        {resourceError ? <p role="alert" className="text-xs text-red-200">{resourceError}</p> : (
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            <div className="rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3"><p className="text-[10px] text-[#7c9086]">Physical RAM</p><p className="mt-1 text-sm font-semibold text-[#dce7e0]">{resources ? formatBytes(resources.totalMemoryBytes) : "Loading…"}</p><p className="text-[10px] text-[#6f8379]">{resources?.memoryLoadPercent == null ? "Usage not reported" : `${resources.memoryLoadPercent}% in use`}</p></div>
            <div className="rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3"><p className="text-[10px] text-[#7c9086]">Available RAM</p><p className="mt-1 text-sm font-semibold text-[#dce7e0]">{resources ? formatBytes(resources.availableMemoryBytes) : "Loading…"}</p></div>
            <div className="rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3"><p className="text-[10px] text-[#7c9086]">Battery</p><p className="mt-1 text-sm font-semibold text-[#dce7e0]">{resources?.batteryPercent == null ? "Not reported" : `${resources.batteryPercent}%`}</p><p className="text-[10px] text-[#6f8379]">{resources?.batteryStatus?.replaceAll("_", " ") ?? "No battery status"}</p></div>
            <div className="rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3"><p className="text-[10px] text-[#7c9086]">CPU kernel time</p><p className="mt-1 text-sm font-semibold text-[#dce7e0]">{formatCpuTime(resources?.cpuKernel100ns ?? null)}</p><p className="text-[10px] text-[#6f8379]">Cumulative since boot</p></div>
            <div className="rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3"><p className="text-[10px] text-[#7c9086]">CPU user time</p><p className="mt-1 text-sm font-semibold text-[#dce7e0]">{formatCpuTime(resources?.cpuUser100ns ?? null)}</p><p className="text-[10px] text-[#6f8379]">Cumulative since boot</p></div>
            <div className="rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3"><p className="text-[10px] text-[#7c9086]">GPU telemetry</p><p className="mt-1 text-sm font-semibold text-[#dce7e0]">Not reported</p><p className="text-[10px] text-[#6f8379]">No GPU driver query is performed</p></div>
          </div>
        )}
        {resources && <p className="mt-2 text-[10px] text-[#60766a]">Snapshot: {new Date(resources.sampledAt).toLocaleTimeString()}. CPU counters are cumulative and are not presented as a live utilisation percentage.</p>}
      </Card>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <div className="mb-4 flex items-center justify-between">
            <div>
              <h2 className="text-sm font-semibold text-[#eff4f1]">Recent Activity</h2>
              <p className="text-xs text-[#7c9086]">
                Real audit records persisted to local SQLite
              </p>
            </div>
            <button
              type="button"
              onClick={() => onNavigate("activity")}
              className="inline-flex items-center gap-1 text-xs text-emerald-400 transition hover:text-emerald-300"
            >
              View all <ArrowRight className="h-3 w-3" />
            </button>
          </div>

          {recentActivity.length === 0 ? (
            <EmptyState
              icon={<Activity className="h-5 w-5" />}
              title="No activity recorded yet"
              description={
                desktopConnected
                  ? "Actions such as changing settings, adding memories, creating tasks, or toggling emergency stop will appear here."
                  : "Activity logging requires the Tauri desktop runtime and local SQLite database."
              }
            />
          ) : (
            <ul className="divide-y divide-[#1a2520]">
              {recentActivity.map((entry) => (
                <li
                  key={entry.id}
                  className="flex items-start justify-between gap-4 py-2.5 text-xs"
                >
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-medium text-[#e6ece9]">{entry.action}</span>
                      <span className="rounded bg-[#141d19] px-1.5 py-0.5 font-mono text-[10px] text-[#8fa198]">
                        {entry.module}
                      </span>
                    </div>
                    <p className="mt-0.5 truncate text-[#7c9086]">{entry.details}</p>
                  </div>
                  <div className="shrink-0 text-right">
                    <StatusBadge
                      label={entry.outcome}
                      tone={
                        entry.outcome === "success"
                          ? "emerald"
                          : entry.outcome === "blocked"
                            ? "amber"
                            : entry.outcome === "failed"
                              ? "red"
                              : "slate"
                      }
                    />
                    <p className="mt-1 font-mono text-[10px] text-[#667a70]">
                      {new Date(entry.createdAt).toLocaleTimeString()}
                    </p>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card className="flex flex-col gap-4">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">Local AI Connection</h2>
            <p className="text-xs text-[#7c9086]">Zero cloud API keys required</p>
          </div>

          <div className="space-y-2 rounded-lg border border-[#1d2a24] bg-[#0a0e0d] p-3 text-xs">
            <div className="flex items-center justify-between">
              <span className="text-[#7c9086]">Endpoint</span>
              <span className="font-mono text-[#d0dcd6]">{ollama.endpoint}</span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-[#7c9086]">Status</span>
              <StatusBadge
                label={ollama.reachable ? "Connected" : "Offline"}
                tone={ollama.reachable ? "emerald" : "red"}
                dot
              />
            </div>
            <div className="flex items-center justify-between">
              <span className="text-[#7c9086]">Authorised Dirs</span>
              <span className="font-mono text-[#d0dcd6]">
                {snapshot.authorizedPathsCount}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-[#7c9086]">Saved Memories</span>
              <span className="font-mono text-[#d0dcd6]">{snapshot.memoryCount}</span>
            </div>
          </div>

          {ollama.error ? (
            <p className="text-[11px] leading-relaxed text-[#92a59b]">{ollama.error}</p>
          ) : null}

          <div className="mt-auto flex gap-2">
            <button
              type="button"
              onClick={onProbeOllama}
              className="flex-1 rounded-lg border border-emerald-500/30 bg-emerald-500/12 px-3 py-2 text-xs font-medium text-emerald-200 transition hover:bg-emerald-500/20"
            >
              Check Ollama
            </button>
            <button
              type="button"
              onClick={() => onNavigate("settings")}
              className="rounded-lg border border-[#223029] bg-[#111815] px-3 py-2 text-xs text-[#b7c7bf] transition hover:bg-[#18221e]"
            >
              Configure
            </button>
          </div>
        </Card>
      </div>

      <Card>
        <div className="mb-4 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">
              Core Architecture Modules (11)
            </h2>
            <p className="text-xs text-[#7c9086]">
              Honest Milestone 1 implementation status — no placeholder modules claimed as complete
            </p>
          </div>
          <div className="flex items-center gap-3 text-xs text-[#7c9086]">
            <button
              type="button"
              onClick={() => onNavigate("memory")}
              className="inline-flex items-center gap-1 hover:text-emerald-300"
            >
              <Brain className="h-3.5 w-3.5" /> Memory
            </button>
            <button
              type="button"
              onClick={() => onNavigate("tasks")}
              className="inline-flex items-center gap-1 hover:text-emerald-300"
            >
              <CheckSquare className="h-3.5 w-3.5" /> Tasks
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
          {agent.activeModules.map((mod) => (
            <div
              key={mod.name}
              className="rounded-lg border border-[#1a2520] bg-[#0a0f0d] p-3.5"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-medium text-[#e6ece9]">{mod.name}</span>
                <ImplementationBadge status={mod.status} />
              </div>
              <p className="mt-1.5 text-[11px] leading-relaxed text-[#7e9288]">
                {mod.summary}
              </p>
            </div>
          ))}
        </div>
      </Card>
    </div>
  );
}
