import {
  Activity,
  Brain,
  CheckSquare,
  Compass,
  Home,
  MessageSquare,
  Settings,
  ShieldCheck,
  Workflow,
  Wrench,
} from "lucide-react";
import type { ComponentType } from "react";
import type { AutonomyMode, NavSection } from "../../types/domain";

export interface NavItem {
  id: NavSection;
  label: string;
  icon: ComponentType<{ className?: string }>;
  shortcut: string;
  tag?: "M1" | "M2" | "M3";
}

export const NAV_ITEMS: NavItem[] = [
  { id: "home", label: "Home", icon: Home, shortcut: "1" },
  { id: "chat", label: "Chat", icon: MessageSquare, shortcut: "2", tag: "M2" },
  { id: "tasks", label: "Tasks", icon: CheckSquare, shortcut: "3" },
  { id: "automations", label: "Automations", icon: Workflow, shortcut: "4", tag: "M3" },
  { id: "research", label: "Research", icon: Compass, shortcut: "5", tag: "M3" },
  { id: "memory", label: "Memory", icon: Brain, shortcut: "6" },
  { id: "tools", label: "Tools", icon: Wrench, shortcut: "7" },
  { id: "activity", label: "Activity", icon: Activity, shortcut: "8" },
  { id: "settings", label: "Settings", icon: Settings, shortcut: "9" },
];

interface SidebarProps {
  activeSection: NavSection;
  onSelect: (section: NavSection) => void;
  autonomyMode: AutonomyMode;
  emergencyStopActive: boolean;
  desktopConnected: boolean;
}

export function Sidebar({
  activeSection,
  onSelect,
  autonomyMode,
  emergencyStopActive,
  desktopConnected,
}: SidebarProps) {
  return (
    <aside
      aria-label="Primary navigation"
      className="flex h-full w-60 shrink-0 flex-col border-r border-[#1a2520] bg-[#0b0f0d]"
    >
      <div className="flex items-center gap-3 border-b border-[#1a2520] px-5 py-4">
        <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-emerald-500/30 bg-emerald-500/10 text-emerald-400">
          <ShieldCheck className="h-5 w-5" />
        </div>
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <span className="text-sm font-semibold tracking-wider text-[#f0f5f2]">
              AURA
            </span>
            <span className="rounded border border-[#223029] bg-[#121a17] px-1.5 py-px font-mono text-[10px] text-[#8fa198]">
              0.1.0
            </span>
          </div>
          <p className="truncate text-[11px] text-[#7b8e85]">Local-first Agent</p>
        </div>
      </div>

      <nav className="flex-1 space-y-0.5 overflow-y-auto px-3 py-3">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          const isActive = activeSection === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelect(item.id)}
              aria-current={isActive ? "page" : undefined}
              className={`group flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-[13px] transition-colors ${
                isActive
                  ? "bg-emerald-500/12 font-medium text-emerald-200 ring-1 ring-emerald-500/25"
                  : "text-[#9cb0a6] hover:bg-[#141d19] hover:text-[#e6ece9]"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon
                  className={`h-4 w-4 transition-colors ${
                    isActive
                      ? "text-emerald-400"
                      : "text-[#6d8278] group-hover:text-[#a8bbb1]"
                  }`}
                />
                <span>{item.label}</span>
              </span>
              <span className="flex items-center gap-1.5">
                {item.tag ? (
                  <span className="rounded bg-[#141d19] px-1.5 py-0.5 font-mono text-[9px] text-[#72857c]">
                    {item.tag}
                  </span>
                ) : null}
                <kbd className="hidden font-mono text-[10px] text-[#55675f] group-hover:inline">
                  ^{item.shortcut}
                </kbd>
              </span>
            </button>
          );
        })}
      </nav>

      <div className="border-t border-[#1a2520] p-3">
        <div className="rounded-lg border border-[#1d2a24] bg-[#0e1412] p-3 text-[11px]">
          <div className="flex items-center justify-between">
            <span className="text-[#7c9086]">Mode</span>
            <span
              className={`font-mono font-medium ${
                emergencyStopActive
                  ? "text-red-300"
                  : autonomyMode === "AUTONOMOUS"
                    ? "text-amber-300"
                    : "text-emerald-300"
              }`}
            >
              {emergencyStopActive ? "HALTED" : autonomyMode}
            </span>
          </div>
          <div className="mt-1.5 flex items-center justify-between">
            <span className="text-[#7c9086]">Runtime</span>
            <span
              className={`font-mono ${
                desktopConnected ? "text-emerald-300" : "text-amber-300"
              }`}
            >
              {desktopConnected ? "Tauri Desktop" : "Web Preview"}
            </span>
          </div>
        </div>
      </div>
    </aside>
  );
}
