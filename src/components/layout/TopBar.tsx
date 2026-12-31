import { OctagonAlert, RefreshCw, ShieldAlert } from "lucide-react";
import type { AutonomyMode, OllamaStatus } from "../../types/domain";
import { StatusBadge } from "./StatusBadge";

interface TopBarProps {
  title: string;
  subtitle: string;
  autonomyMode: AutonomyMode;
  ollama: OllamaStatus;
  emergencyStopActive: boolean;
  checkingOllama: boolean;
  onRefresh: () => void;
  onToggleEmergencyStop: () => void;
}

export function TopBar({
  title,
  subtitle,
  autonomyMode,
  ollama,
  emergencyStopActive,
  checkingOllama,
  onRefresh,
  onToggleEmergencyStop,
}: TopBarProps) {
  return (
    <header className="flex shrink-0 flex-wrap items-center justify-between gap-4 border-b border-[#1a2520] bg-[#0b0f0d]/85 px-6 py-3.5 backdrop-blur">
      <div className="min-w-0">
        <h1 className="text-base font-semibold tracking-tight text-[#eff4f1]">{title}</h1>
        <p className="truncate text-xs text-[#7e9288]">{subtitle}</p>
      </div>

      <div className="flex items-center gap-2.5">
        <StatusBadge
          label={
            ollama.reachable
              ? `Ollama ${ollama.version ?? "online"}`
              : "Ollama offline"
          }
          tone={ollama.reachable ? "emerald" : "slate"}
          dot
        />
        <StatusBadge
          label={`Mode: ${autonomyMode}`}
          tone={autonomyMode === "AUTONOMOUS" ? "amber" : "emerald"}
        />

        <button
          type="button"
          onClick={onRefresh}
          disabled={checkingOllama}
          aria-label="Refresh status"
          className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-[#223029] bg-[#111815] px-2.5 text-xs text-[#b7c7bf] transition hover:border-[#2f4239] hover:bg-[#17211d] disabled:opacity-50"
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${checkingOllama ? "animate-spin text-emerald-400" : ""}`}
          />
          <span className="hidden sm:inline">Refresh</span>
        </button>

        <button
          type="button"
          onClick={onToggleEmergencyStop}
          aria-pressed={emergencyStopActive}
          title="Shortcut: Ctrl+Shift+X"
          className={`inline-flex h-8 items-center gap-1.5 rounded-lg border px-3 text-xs font-medium transition ${
            emergencyStopActive
              ? "border-red-500/60 bg-red-500/20 text-red-200 hover:bg-red-500/30"
              : "border-red-500/30 bg-red-500/10 text-red-300 hover:border-red-500/50 hover:bg-red-500/18"
          }`}
        >
          {emergencyStopActive ? (
            <>
              <ShieldAlert className="h-3.5 w-3.5" />
              <span>Resume Agent</span>
            </>
          ) : (
            <>
              <OctagonAlert className="h-3.5 w-3.5" />
              <span>Emergency Stop</span>
            </>
          )}
        </button>
      </div>
    </header>
  );
}
