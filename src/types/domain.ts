export type NavSection =
  | "home"
  | "chat"
  | "tasks"
  | "automations"
  | "research"
  | "memory"
  | "tools"
  | "activity"
  | "settings";

export type AutonomyMode = "ASK" | "ASSIST" | "AUTONOMOUS";

export type ImplementationStatus = "implemented" | "partial" | "planned";

export type RiskLevel =
  | "read_only"
  | "modify_local"
  | "destructive"
  | "external_comm"
  | "system_sensitive";

export interface ModuleBoundaryStatus {
  name: string;
  status: ImplementationStatus;
  summary: string;
}

export interface AgentStatus {
  state: "idle" | "halted";
  autonomyMode: AutonomyMode;
  emergencyStopActive: boolean;
  milestone: string;
  activeModules: ModuleBoundaryStatus[];
}

export interface OllamaModel {
  name: string;
  sizeBytes: number | null;
  parameterSize: string | null;
  quantizationLevel: string | null;
  modifiedAt: string | null;
}

export interface OllamaStatus {
  endpoint: string;
  reachable: boolean;
  version: string | null;
  models: OllamaModel[];
  error: string | null;
  checkedAt: string;
}

export interface AppSettings {
  autonomyMode: AutonomyMode;
  ollamaEndpoint: string;
  selectedModel: string;
  confirmDestructive: boolean;
  dbPath: string;
}

export interface SystemSnapshot {
  os: string;
  arch: string;
  family: string;
  dataDir: string;
  dbPath: string;
}

export interface ActivityEntry {
  id: string;
  module: string;
  action: string;
  severity: "info" | "warning" | "error" | "security";
  outcome: "success" | "blocked" | "failed" | "pending";
  details: string;
  createdAt: string;
}

export interface MemoryRecord {
  id: string;
  category: "preference" | "fact" | "workflow" | "project" | "other";
  content: string;
  source: string;
  approved: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface TaskRecord {
  id: string;
  title: string;
  description: string;
  status: "pending" | "awaiting_approval" | "running" | "completed" | "failed" | "cancelled";
  autonomyMode: AutonomyMode;
  resultSummary: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface ToolRegistryEntry {
  id: string;
  name: string;
  category: string;
  description: string;
  risk: RiskLevel;
  status: ImplementationStatus;
  enabled: boolean;
  requiresApproval: boolean;
  maxAutonomyMode: AutonomyMode;
  lockedApproval: boolean;
}

export interface AuthorizedPath {
  id: string;
  path: string;
  label: string;
  readOnly: boolean;
  createdAt: string;
}

export interface DashboardSnapshot {
  agent: AgentStatus;
  settings: AppSettings;
  ollama: OllamaStatus;
  system: SystemSnapshot;
  activeTasksCount: number;
  pendingApprovalsCount: number;
  memoryCount: number;
  authorizedPathsCount: number;
  recentActivity: ActivityEntry[];
}

export interface IpcErrorPayload {
  code: string;
  message: string;
}

export interface AgentPlanStep {
  index: number;
  description: string;
  toolId: string;
  arguments: Record<string, unknown>;
  requiresApproval: boolean;
  verificationHint: string | null;
}

export interface AgentRunResult {
  runId: string;
  status: "planned" | "completed" | "awaiting_approval" | "cancelled" | "halted" | "failed";
  plan: { goal: string; steps: AgentPlanStep[]; rationale: string };
  stepResults: Array<{ index: number; toolId: string; result: unknown | null; error: string | null }>;
  summary: string;
}

export type AgentEvent =
  | { type: "started"; runId: string }
  | { type: "delta"; text: string }
  | { type: "completed"; result: AgentRunResult }
  | { type: "failed"; message: string };

export interface PendingApproval {
  id: string;
  task_id: string | null;
  conversation_id: string | null;
  run_id: string | null;
  step_index: number;
  tool_id: string;
  args_json: string;
  reason: string;
  risk_level: RiskLevel;
  status: "pending" | "approved" | "rejected" | "executed" | "expired" | "cancelled";
  result_summary: string | null;
  created_at: string;
  resolved_at: string | null;
  expires_at: string;
}

export interface FileSearchResult {
  name: string;
  relativePath: string;
  sizeBytes: number;
  modifiedAt: string | null;
}

export interface FileSearchResponse {
  rootId: string;
  rootLabel: string;
  query: string;
  results: FileSearchResult[];
  scannedEntries: number;
  truncated: boolean;
  elapsedMs: number;
}

export interface FileContentMatch {
  name: string;
  relativePath: string;
  snippet: string;
  sizeBytes: number;
}

export interface FileContentSearchResponse {
  rootId: string;
  rootLabel: string;
  query: string;
  results: FileContentMatch[];
  scannedFiles: number;
  skippedOversized: number;
  truncated: boolean;
  elapsedMs: number;
}

export interface FileIndexSummary {
  rootId: string;
  indexedFiles: number;
  removedStale: number;
  truncated: boolean;
  elapsedMs: number;
}

export interface ResourceSnapshot {
  totalMemoryBytes: number | null;
  availableMemoryBytes: number | null;
  memoryLoadPercent: number | null;
  batteryPercent: number | null;
  batteryStatus: string | null;
  cpuKernel100ns: number | null;
  cpuUser100ns: number | null;
  sampledAt: string;
}

export interface DocumentText {
  rootId: string;
  relativePath: string;
  fileSizeBytes: number;
  extractedCharacters: number;
  text: string;
  truncated: boolean;
  untrustedContent: boolean;
}

export interface FileOperationPreview {
  approvalId: string;
  rootLabel: string;
  operation: "copy" | "move" | "rename";
  sourceRelative: string;
  destinationRelative: string;
  sourceSizeBytes: number;
  approvalExpiresAt: string;
  requiresApproval: boolean;
}

export interface FileOperationResult {
  operation: string;
  sourceRelative: string;
  destinationRelative: string;
  bytesAffected: number;
  completedAt: string;
}

export interface StoredAgentRun {
  runId: string;
  goal: string;
  modelName: string;
  autonomyMode: AutonomyMode;
  status: string;
  lastExecutedApprovalId: string | null;
  result: AgentRunResult;
  createdAt: string;
  updatedAt: string;
}

export interface Conversation {
  id: string;
  title: string;
  modelName: string | null;
  autonomyMode: AutonomyMode | string;
  createdAt: string;
  updatedAt: string;
}

export interface StoredMessage {
  id: string;
  conversationId: string;
  role: "system" | "user" | "assistant";
  content: string;
  metadataJson: string | null;
  createdAt: string;
}

export type ChatEvent =
  | { type: "started"; runId: string }
  | { type: "delta"; text: string };

export interface ChatStreamResult {
  content: string;
  model: string;
  promptTokens: number | null;
  completionTokens: number | null;
  totalDurationNs: number | null;
  doneReason: string | null;
}
