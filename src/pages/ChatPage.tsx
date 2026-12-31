import { Cpu, MessageSquare, Terminal } from "lucide-react";
import type { DashboardSnapshot, NavSection } from "../types/domain";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";

interface ChatPageProps {
  snapshot: DashboardSnapshot;
  onNavigate: (section: NavSection) => void;
  onProbeOllama: () => void;
}

export function ChatPage({ snapshot, onNavigate, onProbeOllama }: ChatPageProps) {
  const { ollama, settings } = snapshot;

  return (
    <div className="space-y-5">
      <Card>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-[#223029] bg-[#121a17] text-emerald-400">
              <Cpu className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-[#eff4f1]">
                Local Ollama Reasoning
              </h2>
              <p className="text-xs text-[#7c9086]">
                Selected model:{" "}
                <span className="font-mono text-[#c5d4cd]">
                  {settings.selectedModel || "None selected"}
                </span>
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <StatusBadge label="Streaming: Planned (M2)" tone="amber" dot />
            <StatusBadge
              label={ollama.reachable ? "Ollama Ready" : "Ollama Offline"}
              tone={ollama.reachable ? "emerald" : "red"}
              dot
            />
          </div>
        </div>
      </Card>

      <Card>
        <EmptyState
          icon={<MessageSquare className="h-5 w-5" />}
          title="Streaming chat lands in Milestone 2"
          description="Milestone 1 establishes the local Ollama connection-status service, model detection, SQLite conversation schema, and strict loopback endpoint validation. Sending prompts and streaming responses will be enabled once Ollama is installed and Milestone 2 wires `/api/chat` streaming through the Rust Agent Core."
          action={
            <div className="flex flex-wrap items-center justify-center gap-2">
              <button
                type="button"
                onClick={onProbeOllama}
                className="rounded-lg border border-emerald-500/30 bg-emerald-500/12 px-3.5 py-2 text-xs font-medium text-emerald-200 transition hover:bg-emerald-500/20"
              >
                Re-check Ollama
              </button>
              <button
                type="button"
                onClick={() => onNavigate("settings")}
                className="rounded-lg border border-[#223029] bg-[#111815] px-3.5 py-2 text-xs text-[#b7c7bf] transition hover:bg-[#18221e]"
              >
                Configure Endpoint &amp; Model
              </button>
            </div>
          }
        />

        <div className="mt-5 rounded-lg border border-[#1a2520] bg-[#0a0e0d] p-4 text-xs text-[#8ea198]">
          <div className="flex items-center gap-2 font-medium text-[#d5e0da]">
            <Terminal className="h-3.5 w-3.5 text-emerald-400" />
            <span>Local setup (manual, never auto-downloaded)</span>
          </div>
          <p className="mt-2 leading-relaxed">
            AURA never installs or downloads large models automatically and never requires cloud API keys. Install Ollama manually on Windows 11, then pull a model of your choice before Milestone 2.
          </p>
        </div>
      </Card>
    </div>
  );
}
