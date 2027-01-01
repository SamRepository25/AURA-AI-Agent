import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  ActivityEntry,
  AgentEvent,
  AgentRunResult,
  PendingApproval,
  AppSettings,
  AuthorizedPath,
  AutonomyMode,
  DashboardSnapshot,
  DocumentText,
  FileOperationPreview,
  FileOperationResult,
  MemoryRecord,
  OllamaStatus,
  TaskRecord,
  ToolRegistryEntry,
  FileSearchResponse,
  FileContentSearchResponse,
  FileIndexSummary,
  ResourceSnapshot,
  StoredAgentRun,
  Conversation,
  StoredMessage,
  ChatEvent,
  ChatStreamResult,
} from "../types/domain";
import { parseIpcError } from "../types/validation";

/**
 * Returns true when running inside the Tauri 2 desktop runtime.
 * In browser-only preview / Playwright smoke mode, we expose honest disconnected states
 * instead of fabricating backend execution results.
 */
export function isTauriRuntime(): boolean {
  if (typeof window === "undefined") return false;
  return "__TAURI_INTERNALS__" in window;
}

const DESKTOP_REQUIRED_MSG =
  "Desktop backend unavailable (browser preview mode). Launch AURA with `npm run tauri dev` to connect to the Rust backend and SQLite database.";

async function callBackend<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error(DESKTOP_REQUIRED_MSG);
  }
  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    throw new Error(parseIpcError(err));
  }
}

export const ipc = {
  createConversation: () => callBackend<Conversation>("create_conversation"),
  listConversations: (limit = 50, offset = 0) =>
    callBackend<Conversation[]>("list_conversations", { limit, offset }),
  getConversationHistory: (conversationId: string, limit = 100) =>
    callBackend<StoredMessage[]>("get_conversation_history", { conversationId, limit }),
  sendChatMessage: (conversationId: string, content: string, onEvent: (event: ChatEvent) => void) => {
    const channel = new Channel<ChatEvent>();
    channel.onmessage = onEvent;
    return callBackend<ChatStreamResult>("send_chat_message", { conversationId, content, onEvent: channel });
  },
  cancelChatMessage: (runId: string) => callBackend<boolean>("cancel_chat_message", { runId }),
  listPendingApprovals: () => callBackend<PendingApproval[]>("list_pending_approvals"),
  approveToolRequest: (approvalId: string) => callBackend<PendingApproval>("approve_tool_request", { approvalId }),
  rejectToolRequest: (approvalId: string) => callBackend<PendingApproval>("reject_tool_request", { approvalId }),
  executeApprovedTool: (approvalId: string) => callBackend<unknown>("execute_approved_tool", { approvalId }),
  runAgent: (goal: string, onEvent: (event: AgentEvent) => void) => {
    const channel = new Channel<AgentEvent>();
    channel.onmessage = onEvent;
    return callBackend<AgentRunResult>("run_agent", { goal, onEvent: channel });
  },
  cancelAgentRun: (runId: string) => callBackend<boolean>("cancel_agent_run", { runId }),
  listRecoverableAgentRuns: () => callBackend<StoredAgentRun[]>("list_recoverable_agent_runs"),
  getStoredAgentRun: (runId: string) => callBackend<StoredAgentRun>("get_stored_agent_run", { runId }),
  resumeAgentRun: (runId: string, approvalId: string) => callBackend<AgentRunResult>("resume_agent_run", { runId, approvalId }),
  getDashboardSnapshot: () => callBackend<DashboardSnapshot>("get_dashboard_snapshot"),
  getSystemResources: () => callBackend<ResourceSnapshot>("get_system_resources"),
  checkOllamaStatus: (endpoint?: string) =>
    callBackend<OllamaStatus>("check_ollama_status", { endpoint }),
  getSettings: () => callBackend<AppSettings>("get_settings"),
  updateSettings: (payload: {
    autonomyMode: AutonomyMode;
    ollamaEndpoint: string;
    selectedModel: string;
    confirmDestructive: boolean;
  }) => callBackend<AppSettings>("update_settings", payload),
  setEmergencyStop: (active: boolean) =>
    callBackend<boolean>("set_emergency_stop", { active }),
  listActivity: (limit = 50) =>
    callBackend<ActivityEntry[]>("list_activity", { limit }),
  listMemories: () => callBackend<MemoryRecord[]>("list_memories"),
  createMemory: (category: MemoryRecord["category"], content: string) =>
    callBackend<MemoryRecord>("create_memory", { category, content }),
  updateMemory: (
    id: string,
    category: MemoryRecord["category"],
    content: string,
    approved: boolean
  ) => callBackend<MemoryRecord>("update_memory", { id, category, content, approved }),
  deleteMemory: (id: string) => callBackend<void>("delete_memory", { id }),
  listTasks: () => callBackend<TaskRecord[]>("list_tasks"),
  createTask: (title: string, description: string) =>
    callBackend<TaskRecord>("create_task", { title, description }),
  updateTaskStatus: (id: string, status: TaskRecord["status"]) =>
    callBackend<void>("update_task_status", { id, status }),
  deleteTask: (id: string) => callBackend<void>("delete_task", { id }),
  listTools: () => callBackend<ToolRegistryEntry[]>("list_tools"),
  updateToolPermission: (payload: {
    toolId: string;
    enabled: boolean;
    requiresApproval: boolean;
    maxAutonomyMode: AutonomyMode;
  }) => callBackend<ToolRegistryEntry[]>("update_tool_permission", payload),
  listAuthorizedPaths: () => callBackend<AuthorizedPath[]>("list_authorized_paths"),
  addAuthorizedPath: (path: string, label: string, readOnly: boolean) =>
    callBackend<AuthorizedPath>("add_authorized_path", { path, label, readOnly }),
  removeAuthorizedPath: (id: string) =>
    callBackend<void>("remove_authorized_path", { id }),
  searchAuthorizedFilenames: (rootId: string, query: string, extension?: string) =>
    callBackend<FileSearchResponse>("search_authorized_filenames", {
      rootId, query, extension: extension || null, maxResults: 100, maxDepth: 8,
    }),
  searchAuthorizedContent: (rootId: string, query: string) =>
    callBackend<FileContentSearchResponse>("search_authorized_content", {
      rootId, query, maxResults: 50,
    }),
  refreshAuthorizedFileIndex: (rootId: string) =>
    callBackend<FileIndexSummary>("refresh_authorized_file_index", { rootId }),
  extractAuthorizedDocument: (rootId: string, relativePath: string) =>
    callBackend<DocumentText>("extract_authorized_document", { rootId, relativePath }),
  previewFileOperation: (rootId: string, operation: FileOperationPreview["operation"], sourceRelative: string, destinationRelative: string) =>
    callBackend<FileOperationPreview>("preview_file_operation", { rootId, operation, sourceRelative, destinationRelative }),
  executeApprovedFileOperation: (approvalId: string) =>
    callBackend<FileOperationResult>("execute_approved_file_operation", { approvalId }),
};

export function createBrowserPreviewSnapshot(): DashboardSnapshot {
  return {
    agent: {
      state: "idle",
      autonomyMode: "ASK",
      emergencyStopActive: false,
      milestone: "Milestone 1 — Foundation",
      activeModules: [
        {
          name: "Agent Core",
          status: "partial",
          summary: "Boundary, status, and emergency-stop coordination active; LLM loop planned for M2.",
        },
        {
          name: "Planner",
          status: "planned",
          summary: "Plan step schema defined; goal decomposition arrives in M2.",
        },
        {
          name: "Model Manager",
          status: "implemented",
          summary: "Local loopback Ollama detection, version probe, and model listing (Rust IPC).",
        },
        {
          name: "Tool Manager",
          status: "partial",
          summary: "Static registry and SQLite permission persistence (Rust IPC); dispatch in M2.",
        },
        {
          name: "Permission Engine",
          status: "implemented",
          summary: "ASK/ASSIST/AUTONOMOUS policy engine enforced outside the LLM.",
        },
        {
          name: "Memory Manager",
          status: "implemented",
          summary: "SQLite user-controlled CRUD for approved memories (Rust IPC).",
        },
        {
          name: "File Intelligence",
          status: "partial",
          summary: "Authorised-path allow-list and traversal guards implemented; indexing in M3.",
        },
        {
          name: "Windows Agent",
          status: "partial",
          summary: "Safe read-only OS metadata snapshot; command runner planned with approval gate.",
        },
        {
          name: "Task Engine",
          status: "implemented",
          summary: "SQLite-backed task records and status transitions (Rust IPC).",
        },
        {
          name: "Verification Engine",
          status: "planned",
          summary: "Verification contract defined; post-action verification arrives in M2.",
        },
        {
          name: "Activity Logger",
          status: "implemented",
          summary: "Persistent SQLite execution & security audit log (Rust IPC).",
        },
      ],
    },
    settings: {
      autonomyMode: "ASK",
      ollamaEndpoint: "http://127.0.0.1:11434",
      selectedModel: "",
      confirmDestructive: true,
      dbPath: "Requires Tauri desktop runtime (%LOCALAPPDATA%\\AURA\\aura.db)",
    },
    ollama: {
      endpoint: "http://127.0.0.1:11434",
      reachable: false,
      version: null,
      models: [],
      error: "Running in browser preview mode without Tauri IPC backend.",
      checkedAt: new Date().toISOString(),
    },
    system: {
      os: "browser-preview",
      arch: "n/a",
      family: "web",
      dataDir: "Unavailable in browser preview",
      dbPath: "Unavailable in browser preview",
    },
    activeTasksCount: 0,
    pendingApprovalsCount: 0,
    memoryCount: 0,
    authorizedPathsCount: 0,
    recentActivity: [],
  };
}
