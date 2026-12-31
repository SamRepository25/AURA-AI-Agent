import { useCallback, useState } from "react";
import type { NavSection } from "./types/domain";
import { useAuraState } from "./hooks/useAuraState";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { Sidebar } from "./components/layout/Sidebar";
import { TopBar } from "./components/layout/TopBar";
import { ErrorBanner } from "./components/ui/ErrorBanner";
import { Spinner } from "./components/ui/Spinner";
import { HomePage } from "./pages/HomePage";
import { ChatPage } from "./pages/ChatPage";
import { TasksPage } from "./pages/TasksPage";
import { AutomationsPage } from "./pages/AutomationsPage";
import { ResearchPage } from "./pages/ResearchPage";
import { MemoryPage } from "./pages/MemoryPage";
import { ToolsPage } from "./pages/ToolsPage";
import { ActivityPage } from "./pages/ActivityPage";
import { SettingsPage } from "./pages/SettingsPage";

const SECTION_META: Record<NavSection, { title: string; subtitle: string }> = {
  home: {
    title: "Home",
    subtitle: "System status, local AI connection, autonomy mode, and module health",
  },
  chat: {
    title: "Chat",
    subtitle: "Local reasoning workspace powered by Ollama (streaming in Milestone 2)",
  },
  tasks: {
    title: "Tasks",
    subtitle: "SQLite-backed task tracking and future multi-step execution queue",
  },
  automations: {
    title: "Automations",
    subtitle: "Planned rule-based and scheduled local workflows",
  },
  research: {
    title: "Research",
    subtitle: "Planned document and file intelligence scoped to authorised folders",
  },
  memory: {
    title: "Memory",
    subtitle: "Review, edit, approve, and delete local user-controlled memories",
  },
  tools: {
    title: "Tools",
    subtitle: "Tool registry and Rust-enforced permission matrix",
  },
  activity: {
    title: "Activity",
    subtitle: "Persistent local execution and security audit history",
  },
  settings: {
    title: "Settings",
    subtitle: "Autonomy mode, Ollama endpoint, model selection, and authorised paths",
  },
};

export default function App() {
  const [activeSection, setActiveSection] = useState<NavSection>("home");
  const {
    desktopConnected,
    snapshot,
    loading,
    checkingOllama,
    error,
    setError,
    refresh,
    refreshOllama,
    toggleEmergencyStop,
  } = useAuraState();

  const handleNavigate = useCallback((section: NavSection) => {
    setActiveSection(section);
  }, []);

  useKeyboardShortcuts({
    onNavigate: handleNavigate,
    onToggleEmergencyStop: () => {
      void toggleEmergencyStop();
    },
  });

  const meta = SECTION_META[activeSection];

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#090c0b] text-[#e6ece9]">
      <Sidebar
        activeSection={activeSection}
        onSelect={handleNavigate}
        autonomyMode={snapshot.settings.autonomyMode}
        emergencyStopActive={snapshot.agent.emergencyStopActive}
        desktopConnected={desktopConnected}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar
          title={meta.title}
          subtitle={meta.subtitle}
          autonomyMode={snapshot.settings.autonomyMode}
          ollama={snapshot.ollama}
          emergencyStopActive={snapshot.agent.emergencyStopActive}
          checkingOllama={checkingOllama}
          onRefresh={() => {
            void refreshOllama();
          }}
          onToggleEmergencyStop={() => {
            void toggleEmergencyStop();
          }}
        />

        <main className="flex-1 overflow-y-auto px-6 py-5">
          <div className="mx-auto max-w-6xl space-y-5">
            {snapshot.agent.emergencyStopActive ? (
              <div
                role="alert"
                className="rounded-lg border border-red-500/45 bg-red-500/12 px-4 py-3 text-xs text-red-200"
              >
                <span className="font-semibold">Emergency Stop Active:</span> All tool execution
                and permission mutations are blocked until you click{" "}
                <strong>Resume Agent</strong> (or press{" "}
                <kbd className="rounded bg-black/30 px-1 py-0.5 font-mono">Ctrl+Shift+X</kbd>
                ).
              </div>
            ) : null}

            {error ? (
              <ErrorBanner message={error} onDismiss={() => setError(null)} />
            ) : null}

            {loading ? (
              <div className="py-12 text-center">
                <Spinner label="Connecting to AURA backend..." />
              </div>
            ) : null}

            {!loading && activeSection === "home" ? (
              <HomePage
                snapshot={snapshot}
                desktopConnected={desktopConnected}
                onNavigate={handleNavigate}
                onProbeOllama={() => {
                  void refreshOllama();
                }}
              />
            ) : null}

            {!loading && activeSection === "chat" ? (
              <ChatPage
                snapshot={snapshot}
                onNavigate={handleNavigate}
                onProbeOllama={() => {
                  void refreshOllama();
                }}
              />
            ) : null}

            {!loading && activeSection === "tasks" ? (
              <TasksPage
                desktopConnected={desktopConnected}
                onChanged={() => {
                  void refresh();
                }}
              />
            ) : null}

            {!loading && activeSection === "automations" ? <AutomationsPage /> : null}
            {!loading && activeSection === "research" ? <ResearchPage /> : null}

            {!loading && activeSection === "memory" ? (
              <MemoryPage
                desktopConnected={desktopConnected}
                onChanged={() => {
                  void refresh();
                }}
              />
            ) : null}

            {!loading && activeSection === "tools" ? (
              <ToolsPage desktopConnected={desktopConnected} />
            ) : null}

            {!loading && activeSection === "activity" ? (
              <ActivityPage desktopConnected={desktopConnected} />
            ) : null}

            {!loading && activeSection === "settings" ? (
              <SettingsPage
                snapshot={snapshot}
                desktopConnected={desktopConnected}
                onSaved={() => {
                  void refresh();
                }}
                onProbeOllama={(endpointOverride) => {
                  void refreshOllama(endpointOverride);
                }}
              />
            ) : null}
          </div>
        </main>
      </div>
    </div>
  );
}
