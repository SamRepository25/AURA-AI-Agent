import { StrictMode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatStreamResult, Conversation, DashboardSnapshot, StoredMessage } from "../types/domain";

const { ipcMock } = vi.hoisted(() => ({
  ipcMock: {
    listPendingApprovals: vi.fn(),
    listRecoverableAgentRuns: vi.fn(),
    listConversations: vi.fn(),
    createConversation: vi.fn(),
    getConversationHistory: vi.fn(),
    sendChatMessage: vi.fn(),
    cancelChatMessage: vi.fn(),
  },
}));

vi.mock("../services/ipc", () => ({
  ipc: ipcMock,
  isTauriRuntime: () => true,
}));

import { ChatPage } from "../pages/ChatPage";

const conversation: Conversation = {
  id: "conversation-1",
  title: "New conversation",
  modelName: "qwen3:4b",
  autonomyMode: "ASK",
  createdAt: "2027-01-01T00:00:00Z",
  updatedAt: "2027-01-01T00:00:00Z",
};

const snapshot: DashboardSnapshot = {
  agent: {
    state: "idle",
    autonomyMode: "ASK",
    emergencyStopActive: false,
    milestone: "4",
    activeModules: [],
  },
  settings: {
    autonomyMode: "ASK",
    ollamaEndpoint: "http://127.0.0.1:11434",
    selectedModel: "qwen3:4b",
    confirmDestructive: true,
    dbPath: "local",
  },
  ollama: {
    endpoint: "http://127.0.0.1:11434",
    reachable: true,
    version: "0.40.26",
    models: [],
    error: null,
    checkedAt: "2027-01-01T00:00:00Z",
  },
  system: { os: "Windows", arch: "x64", family: "windows", dataDir: "local", dbPath: "local" },
  activeTasksCount: 0,
  pendingApprovalsCount: 0,
  memoryCount: 0,
  authorizedPathsCount: 0,
  recentActivity: [],
};

describe("ChatPage conversation initialization", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    ipcMock.listPendingApprovals.mockResolvedValue([]);
    ipcMock.listRecoverableAgentRuns.mockResolvedValue([]);
    ipcMock.listConversations.mockResolvedValue([]);
    ipcMock.createConversation.mockResolvedValue(conversation);
    ipcMock.getConversationHistory.mockResolvedValue([]);
    ipcMock.sendChatMessage.mockResolvedValue({
      content: "Reply",
      model: "qwen3:4b",
      promptTokens: null,
      completionTokens: null,
      totalDurationNs: null,
      doneReason: "stop",
    } satisfies ChatStreamResult);
    ipcMock.cancelChatMessage.mockResolvedValue(true);
  });

  it("creates only one initial conversation under React StrictMode", async () => {
    render(
      <StrictMode>
        <ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />
      </StrictMode>,
    );

    await waitFor(() => expect(screen.getByRole("button", { name: "New conversation" })).toBeEnabled());
    expect(ipcMock.listConversations).toHaveBeenCalledTimes(1);
    expect(ipcMock.createConversation).toHaveBeenCalledTimes(1);
    expect(ipcMock.getConversationHistory).toHaveBeenCalledWith("conversation-1", 100);
  });

  it("creates and selects a new conversation without carrying old messages", async () => {
    const user = userEvent.setup();
    const nextConversation = { ...conversation, id: "conversation-2", title: "New conversation" };
    ipcMock.createConversation
      .mockResolvedValueOnce(conversation)
      .mockResolvedValueOnce(nextConversation);
    ipcMock.getConversationHistory.mockResolvedValueOnce([{
      id: "old-user",
      conversationId: conversation.id,
      role: "user",
      content: "Old conversation text",
      metadataJson: null,
      createdAt: conversation.createdAt,
    }]);
    render(<ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />);
    await screen.findByText("Old conversation text");

    await user.click(screen.getByRole("button", { name: "New conversation" }));

    await waitFor(() => expect(screen.getByLabelText("History")).toHaveValue(nextConversation.id));
    expect(screen.queryByText("Old conversation text")).not.toBeInTheDocument();
    expect(ipcMock.createConversation).toHaveBeenCalledTimes(2);
  });

  it("submits a multiline message once and displays a long wrapped response", async () => {
    const user = userEvent.setup();
    let resolveRequest: ((result: ChatStreamResult) => void) | undefined;
    ipcMock.sendChatMessage.mockImplementation((_id, _content, onEvent) => new Promise((resolve) => {
      resolveRequest = resolve;
      onEvent({ type: "started", runId: "run-1" });
    }));
    render(<ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New conversation" })).toBeEnabled());
    ipcMock.listConversations.mockResolvedValue([conversation]);

    const multiline = "First line\nSecond line";
    await user.type(screen.getByRole("textbox"), multiline);
    const form = screen.getByRole("button", { name: "Send" }).closest("form");
    expect(form).not.toBeNull();
    fireEvent.submit(form!);
    fireEvent.submit(form!);
    expect(ipcMock.sendChatMessage).toHaveBeenCalledTimes(1);
    expect(ipcMock.sendChatMessage).toHaveBeenCalledWith("conversation-1", multiline, expect.any(Function));

    const longReply = `${"word ".repeat(700)}\nSecond paragraph`;
    resolveRequest?.({
      content: longReply,
      model: "qwen3:4b",
      promptTokens: null,
      completionTokens: null,
      totalDurationNs: null,
      doneReason: "stop",
    });
    const replyNode = await screen.findByText((_, element) =>
      element?.tagName === "P" && element.textContent === longReply,
    );
    expect(replyNode).toHaveClass("break-words");
  });

  it("shows an active pending message as sending instead of interrupted", async () => {
    const user = userEvent.setup();
    ipcMock.sendChatMessage.mockImplementation((_id, _content, onEvent) => new Promise(() => {
      onEvent({ type: "started", runId: "run-pending" });
    }));
    render(<ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New conversation" })).toBeEnabled());
    await user.type(screen.getByRole("textbox"), "A request still in progress");
    await user.click(screen.getByRole("button", { name: "Send" }));

    expect(await screen.findByText("Sending")).toBeInTheDocument();
    expect(screen.queryByText("Interrupted")).not.toBeInTheDocument();
  });

  it("keeps partial output and marks a failed request clearly", async () => {
    const user = userEvent.setup();
    ipcMock.sendChatMessage.mockImplementation((_id, _content, onEvent) => {
      onEvent({ type: "started", runId: "run-failed" });
      onEvent({ type: "delta", text: "Partial answer" });
      return Promise.reject(new Error("[OLLAMA_UNAVAILABLE] Local Ollama disconnected."));
    });
    render(<ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New conversation" })).toBeEnabled());
    await user.type(screen.getByRole("textbox"), "Answer, then fail");
    await user.click(screen.getByRole("button", { name: "Send" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Local Ollama disconnected");
    expect(screen.getByText("Partial answer")).toBeInTheDocument();
    expect(screen.getByText("Partial response · Error")).toBeInTheDocument();
    expect(screen.getByText("Failed")).toBeInTheDocument();
  });

  it("marks cancellation and retains the partial response", async () => {
    const user = userEvent.setup();
    let rejectRequest: ((error: Error) => void) | undefined;
    ipcMock.sendChatMessage.mockImplementation((_id, _content, onEvent) => new Promise((_resolve, reject) => {
      rejectRequest = reject;
      onEvent({ type: "started", runId: "run-cancelled" });
      onEvent({ type: "delta", text: "Partial before stop" });
    }));
    render(<ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New conversation" })).toBeEnabled());
    await user.type(screen.getByRole("textbox"), "Please start a long answer");
    await user.click(screen.getByRole("button", { name: "Send" }));
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    expect(ipcMock.cancelChatMessage).toHaveBeenCalledWith("run-cancelled");
    expect(screen.getByRole("button", { name: "Stopping…" })).toBeDisabled();
    rejectRequest?.(new Error("[CANCELLED] Operation cancelled"));

    expect(await screen.findByRole("status")).toHaveTextContent("Response cancelled");
    expect(screen.getByText("Partial before stop")).toBeInTheDocument();
    expect(screen.getByText("Partial response · Cancelled")).toBeInTheDocument();
  });

  it("restores cancellation and failure labels from persisted metadata", async () => {
    const stored: StoredMessage[] = [
      {
        id: "user-cancelled",
        conversationId: conversation.id,
        role: "user",
        content: "Long request",
        metadataJson: JSON.stringify({ status: "cancelled" }),
        createdAt: conversation.createdAt,
      },
      {
        id: "assistant-partial",
        conversationId: conversation.id,
        role: "assistant",
        content: "Partial output",
        metadataJson: JSON.stringify({ status: "cancelled" }),
        createdAt: conversation.updatedAt,
      },
    ];
    ipcMock.listConversations.mockResolvedValue([conversation]);
    ipcMock.getConversationHistory.mockResolvedValue(stored);
    render(<ChatPage snapshot={snapshot} onNavigate={vi.fn()} onProbeOllama={vi.fn()} />);

    expect(await screen.findByText("Cancelled")).toBeInTheDocument();
    expect(screen.getByText("Partial response · Cancelled")).toBeInTheDocument();
    expect(screen.getByText("Partial output")).toBeInTheDocument();
  });
});
