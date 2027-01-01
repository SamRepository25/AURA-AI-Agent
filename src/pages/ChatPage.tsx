import { useEffect, useRef, useState } from "react";
import { Bot, Cpu, Send, Square, Terminal } from "lucide-react";
import type { AgentEvent, AgentRunResult, DashboardSnapshot, NavSection, PendingApproval, StoredAgentRun, Conversation, StoredMessage, ChatEvent } from "../types/domain";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { ipc, isTauriRuntime } from "../services/ipc";

interface ChatPageProps {
  snapshot: DashboardSnapshot;
  onNavigate: (section: NavSection) => void;
  onProbeOllama: () => void;
}

interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  result?: AgentRunResult;
  status?: "pending" | "completed" | "cancelled" | "failed" | "interrupted";
}

function storedMessageStatus(metadataJson: string | null): ChatMessage["status"] {
  if (!metadataJson) return "completed";
  try {
    const metadata: unknown = JSON.parse(metadataJson);
    if (!metadata || typeof metadata !== "object" || !("status" in metadata)) {
      return "completed";
    }
    const status = (metadata as { status?: unknown }).status;
    if (status === "pending") return "interrupted";
    if (status === "cancelled" || status === "failed" || status === "completed") return status;
  } catch {
    return "completed";
  }
  return "completed";
}

function messageStatusLabel(status: ChatMessage["status"], role: ChatMessage["role"]): string | null {
  if (!status || status === "completed") return null;
  if (status === "pending") return role === "user" ? "Sending" : "Generating";
  if (status === "interrupted") return "Interrupted";
  if (status === "cancelled") return role === "assistant" ? "Partial response · Cancelled" : "Cancelled";
  return role === "assistant" ? "Partial response · Error" : "Failed";
}

export function ChatPage({ snapshot, onNavigate, onProbeOllama }: ChatPageProps) {
  const { ollama, settings } = snapshot;
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [prompt, setPrompt] = useState("");
  const [stream, setStream] = useState("");
  const [running, setRunning] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [runId, setRunId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [approvals, setApprovals] = useState<PendingApproval[]>([]);
  const [recoverableRuns, setRecoverableRuns] = useState<StoredAgentRun[]>([]);
  const [resumingRunId, setResumingRunId] = useState<string | null>(null);
  const [chatMode, setChatMode] = useState<"chat" | "agent">("chat");
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [loadingConversation, setLoadingConversation] = useState(true);
  const [creatingConversation, setCreatingConversation] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const activeRun = useRef<string | null>(null);
  const conversationInitializationStarted = useRef(false);
  const requestInFlight = useRef(false);
  const conversationLoadSequence = useRef(0);

  const refreshRuns = async () => {
    if (!isTauriRuntime()) return;
    try { setRecoverableRuns(await ipc.listRecoverableAgentRuns()); }
    catch (err) { setError(err instanceof Error ? err.message : "Could not load saved agent runs."); }
  };

  const refreshApprovals = async () => {
    if (!isTauriRuntime()) return;
    try { setApprovals(await ipc.listPendingApprovals()); }
    catch (err) { setError(err instanceof Error ? err.message : "Could not load pending approvals."); }
  };

  useEffect(() => {
    void refreshApprovals();
    void refreshRuns();
    const initializeConversation = async () => {
      if (conversationInitializationStarted.current) return;
      conversationInitializationStarted.current = true;
      if (!isTauriRuntime()) { setLoadingConversation(false); return; }
      try {
        const existing = await ipc.listConversations(50, 0);
        setConversations(existing);
        const selected = existing[0] ?? await ipc.createConversation();
        if (existing.length === 0) setConversations([selected]);
        const history = await ipc.getConversationHistory(selected.id, 100);
        setConversationId(selected.id);
        setMessages(history.filter((item) => item.role !== "system").map((item) => ({
          id: item.id,
          role: item.role as "user" | "assistant",
          content: item.content,
          status: storedMessageStatus(item.metadataJson),
        })));
      } catch (err) {
        setError(err instanceof Error ? err.message : "Could not open a conversation.");
      } finally { setLoadingConversation(false); }
    };
    void initializeConversation();
  }, []);

  const openConversation = async (id: string) => {
    if (running || requestInFlight.current || creatingConversation) return;
    const sequence = ++conversationLoadSequence.current;
    setLoadingConversation(true); setError(null);
    try {
      const history = await ipc.getConversationHistory(id, 100);
      if (sequence !== conversationLoadSequence.current) return;
      setConversationId(id);
      setMessages(history.filter((item) => item.role !== "system").map((item: StoredMessage) => ({
        id: item.id,
        role: item.role as "user" | "assistant",
        content: item.content,
        status: storedMessageStatus(item.metadataJson),
      })));
    } catch (err) { setError(err instanceof Error ? err.message : "Could not load conversation history."); }
    finally { if (sequence === conversationLoadSequence.current) setLoadingConversation(false); }
  };

  const startNewConversation = async () => {
    if (running || requestInFlight.current || loadingConversation || creatingConversation) return;
    const sequence = ++conversationLoadSequence.current;
    setCreatingConversation(true); setLoadingConversation(true); setError(null); setNotice(null);
    try {
      const created = await ipc.createConversation();
      if (sequence !== conversationLoadSequence.current) return;
      setConversations((items) => [created, ...items.filter((item) => item.id !== created.id)]);
      setConversationId(created.id); setMessages([]);
    } catch (err) { setError(err instanceof Error ? err.message : "Could not create a conversation."); }
    finally {
      if (sequence === conversationLoadSequence.current) setLoadingConversation(false);
      setCreatingConversation(false);
    }
  };

  const approveAndExecute = async (id: string) => {
    try {
      await ipc.approveToolRequest(id);
      const result = await ipc.executeApprovedTool(id);
      setApprovals((items) => items.filter((item) => item.id !== id));
      await refreshRuns();
      setMessages((items) => [...items, {
        id: crypto.randomUUID(),
        role: "assistant",
        content: "The approved step was executed and recorded. The original plan remains paused until you explicitly choose Resume remaining steps; AURA will revalidate current permissions before continuing. Result: " + JSON.stringify(result),
      }]);
    } catch (err) { setError(err instanceof Error ? err.message : "Approved tool execution failed."); }
  };

  const canResumeRun = (run: StoredAgentRun) => {
    const lastStep = run.result.stepResults[run.result.stepResults.length - 1];
    if (!run.lastExecutedApprovalId || !lastStep?.result || typeof lastStep.result !== "object") return false;
    return (lastStep.result as { status?: string }).status === "completed";
  };

  const resumeRun = async (run: StoredAgentRun) => {
    if (!run.lastExecutedApprovalId || resumingRunId) return;
    setResumingRunId(run.runId); setError(null); setRunning(true); setRunId(run.runId); activeRun.current = run.runId;
    try {
      const result = await ipc.resumeAgentRun(run.runId, run.lastExecutedApprovalId);
      setMessages((items) => [...items, { id: crypto.randomUUID(), role: "assistant", content: result.summary, result }]);
      await refreshApprovals();
      await refreshRuns();
    } catch (err) { setError(err instanceof Error ? err.message : "Could not resume the saved run."); }
    finally { setResumingRunId(null); setRunning(false); setRunId(null); activeRun.current = null; }
  };

  const formatApprovalArguments = (raw: string): string => {
    try {
      const parsed: unknown = JSON.parse(raw);
      return JSON.stringify(parsed, null, 2);
    } catch {
      return raw;
    }
  };

  const rejectApproval = async (id: string) => {
    try { await ipc.rejectToolRequest(id); setApprovals((items) => items.filter((item) => item.id !== id)); }
    catch (err) { setError(err instanceof Error ? err.message : "Could not reject approval."); }
  };

  const send = async () => {
    const goal = prompt.trim();
    if (!goal || running || requestInFlight.current || loadingConversation || creatingConversation) return;
    if (!isTauriRuntime()) {
      setError("Chat execution is available in the AURA Windows desktop runtime, not browser preview.");
      return;
    }
    if (!settings.selectedModel.trim()) {
      setError("Select a local Ollama model in Settings before starting a conversation.");
      return;
    }
    if (new TextEncoder().encode(goal).length > 4_000) {
      setError("Your message is longer than the 4,000-byte limit.");
      return;
    }
    requestInFlight.current = true;
    const userMessageId = crypto.randomUUID();
    let partialContent = "";
    const modeAtSend = chatMode;
    setPrompt(""); setError(null); setNotice(null); setStream(""); setRunning(true);
    setMessages((items) => [...items, {
      id: userMessageId,
      role: "user",
      content: goal,
      status: modeAtSend === "chat" ? "pending" : undefined,
    }]);
    try {
      if (modeAtSend === "chat") {
        let id = conversationId;
        if (!id) {
          const created = await ipc.createConversation();
          id = created.id; setConversationId(id); setConversations((items) => [created, ...items]);
        }
        const result = await ipc.sendChatMessage(id, goal, (event: ChatEvent) => {
          if (event.type === "started") { activeRun.current = event.runId; setRunId(event.runId); }
          else if (event.type === "delta") {
            partialContent += event.text;
            setStream((value) => value + event.text);
          }
        });
        setMessages((items) => [
          ...items.map((item) => item.id === userMessageId ? { ...item, status: "completed" as const } : item),
          { id: crypto.randomUUID(), role: "assistant", content: result.content, status: "completed" },
        ]);
        try {
          setConversations(await ipc.listConversations(50, 0));
        } catch {
          setNotice("Reply saved, but conversation navigation could not be refreshed.");
        }
      } else {
        const result = await ipc.runAgent(goal, (event: AgentEvent) => {
          if (event.type === "started") { activeRun.current = event.runId; setRunId(event.runId); }
          else if (event.type === "delta") setStream((value) => value + event.text);
          else if (event.type === "failed") setError(event.message);
          else if (event.type === "completed") setMessages((items) => [...items, { id: crypto.randomUUID(), role: "assistant", content: event.result.summary, result: event.result }]);
        });
        if (!result) throw new Error("Agent returned no result.");
        setMessages((items) => items.map((item) => item.id === userMessageId ? { ...item, status: "completed" } : item));
        await refreshApprovals(); await refreshRuns();
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : "The request failed.";
      const cancelled = message.includes("[CANCELLED]");
      setMessages((items) => [
        ...items.map((item) => item.id === userMessageId
          ? { ...item, status: cancelled ? "cancelled" as const : "failed" as const }
          : item),
        ...(modeAtSend === "chat" && partialContent.trim()
          ? [{
              id: crypto.randomUUID(),
              role: "assistant" as const,
              content: partialContent,
              status: cancelled ? "cancelled" as const : "failed" as const,
            }]
          : []),
      ]);
      if (cancelled) setNotice("Response cancelled. Any partial text is marked in the conversation.");
      else setError(message);
    }
    finally {
      activeRun.current = null;
      setRunId(null);
      setRunning(false);
      setCancelling(false);
      setStream("");
      requestInFlight.current = false;
    }
  };

  const cancel = async () => {
    const id = activeRun.current;
    if (!id || cancelling) return;
    setCancelling(true);
    try {
      if (chatMode === "chat") await ipc.cancelChatMessage(id);
      else await ipc.cancelAgentRun(id);
    } catch (err) {
      setCancelling(false);
      setError(err instanceof Error ? err.message : "Could not cancel the active run.");
    }
  };

  return (
    <div className="space-y-5">
      <Card>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-[#223029] bg-[#121a17] text-emerald-400">
              <Cpu className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-[#eff4f1]">Local AI Workspace</h2>
              <p className="text-xs text-[#7c9086]">Model: <span className="font-mono text-[#c5d4cd]">{settings.selectedModel || "None selected"}</span> · Autonomy: {settings.autonomyMode}</p>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <StatusBadge label={running ? (cancelling ? "Stopping response" : chatMode === "chat" ? "Generating response" : "Agent running") : "Ready"} tone={running ? "amber" : "emerald"} dot />
            <StatusBadge label={ollama.reachable ? "Ollama Ready" : "Ollama Offline"} tone={ollama.reachable ? "emerald" : "red"} dot />
          </div>
        </div>
      </Card>

      <Card>
        <div className="flex flex-wrap items-center gap-2">
          {chatMode === "chat" && <>
            <label className="ml-2 text-xs text-[#8ea198]" htmlFor="aura-conversation">History</label>
            <select id="aura-conversation" value={conversationId ?? ""} onChange={(event) => void openConversation(event.target.value)} disabled={running || loadingConversation} className="min-w-40 max-w-64 rounded-md border border-[#26352d] bg-[#0a0f0c] px-2 py-1.5 text-xs text-[#dce7e0]">
              {conversations.map((item) => <option key={item.id} value={item.id}>{item.title}</option>)}
            </select>
            <button type="button" onClick={() => void startNewConversation()} disabled={running || loadingConversation || creatingConversation} className="rounded-md border border-[#2b4035] px-2.5 py-1.5 text-xs text-emerald-200 disabled:opacity-50">{creatingConversation ? "Creating…" : "New conversation"}</button>
          </>}
        </div>
      </Card>

      {recoverableRuns.length > 0 && <Card>
        <h3 className="mb-2 text-xs font-semibold text-[#dce7e0]">Saved runs requiring attention</h3>
        <p className="mb-3 text-[10px] text-[#82968c]">AURA persists paused plans so they remain visible after restart. A saved plan is not automatically resumed; review it and start a fresh run to avoid replaying completed actions.</p>
        <div className="space-y-2">{recoverableRuns.map((run) => <div key={run.runId} className="rounded-lg border border-[#223029] bg-[#0b110e] p-3"><div className="flex flex-wrap items-center justify-between gap-2"><StatusBadge label={run.status.replaceAll("_", " ")} tone="amber" /><span className="font-mono text-[10px] text-[#6f8379]">{run.runId.slice(0, 8)}</span></div><p className="mt-2 text-xs text-[#cbd8d0]">{run.goal}</p><p className="mt-1 text-[10px] text-[#7f9489]">{run.result.plan.steps.length} planned step(s) · {run.result.stepResults.length} recorded result(s) · Updated {new Date(run.updatedAt).toLocaleString()}</p><div className="mt-2 flex flex-wrap gap-2"><button type="button" onClick={() => setPrompt(run.goal)} className="rounded-md border border-[#2b4035] px-2.5 py-1 text-[10px] text-emerald-200">Reuse goal in a new run</button>{canResumeRun(run) && <button type="button" disabled={resumingRunId !== null} onClick={() => void resumeRun(run)} className="rounded-md bg-emerald-500 px-2.5 py-1 text-[10px] font-semibold text-[#07100b] disabled:opacity-50">{resumingRunId === run.runId ? "Resuming…" : "Resume remaining steps"}</button>}</div></div>)}</div>
      </Card>}

      <Card>
        <div className="mb-4 flex flex-wrap items-center gap-2 border-b border-[#1b2721] pb-3"><button type="button" disabled={running} onClick={() => setChatMode("chat")} className={`rounded-md px-3 py-1.5 text-xs font-medium ${chatMode === "chat" ? "bg-emerald-500 text-[#07100b]" : "border border-[#26352d] text-[#a9bbb0]"}`}>Conversation</button><button type="button" disabled={running} onClick={() => setChatMode("agent")} className={`rounded-md px-3 py-1.5 text-xs font-medium ${chatMode === "agent" ? "bg-emerald-500 text-[#07100b]" : "border border-[#26352d] text-[#a9bbb0]"}`}>Plan &amp; Act</button><span className="text-[10px] text-[#71877b]">{chatMode === "chat" ? "Text-only local conversation · no tools execute" : "Creates a tool plan subject to ASK/ASSIST/AUTONOMOUS policy"}</span></div>
        <div className="min-h-[320px] space-y-4">
          {messages.length === 0 && !running ? (
            <div className="flex min-h-[280px] flex-col items-center justify-center text-center">
              <Bot className="mb-3 h-8 w-8 text-emerald-400" />
              <h3 className="text-sm font-semibold text-[#eff4f1]">{chatMode === "chat" ? "What would you like to talk about?" : "What would you like AURA to do?"}</h3>
              <p className="mt-2 max-w-md text-xs leading-relaxed text-[#81958b]">{chatMode === "chat" ? "Chat with your local Ollama model. Conversation mode produces text only and never executes tools." : "AURA plans with your local Ollama model. ASK mode only creates a plan; ASSIST and AUTONOMOUS remain subject to Rust permission and approval rules."}</p>
              <button type="button" onClick={onProbeOllama} className="mt-4 text-xs text-emerald-300 hover:text-emerald-200">Re-check local Ollama</button>
              {!settings.selectedModel && <button type="button" onClick={() => onNavigate("settings")} className="mt-2 text-xs text-[#9eafa6] hover:text-white">Configure model in Settings</button>}
            </div>
          ) : (
            <div className="space-y-4">
              {messages.map((message) => (
                <div key={message.id} className={`min-w-0 break-words ${message.role === "user" ? "ml-8 rounded-xl border border-emerald-500/20 bg-emerald-500/10 p-3" : "mr-8 rounded-xl border border-[#223029] bg-[#0d1310] p-3"}`}>
                  <div className="mb-1 flex items-center gap-2 text-[10px] font-semibold uppercase tracking-wider text-[#7f9489]">
                    {message.role === "user" ? "You" : "AURA"}
                    {messageStatusLabel(message.status, message.role) && <span className={`rounded px-1.5 py-0.5 normal-case tracking-normal ${message.status === "failed" || message.status === "interrupted" ? "bg-red-500/10 text-red-200" : "bg-amber-500/10 text-amber-200"}`}>{messageStatusLabel(message.status, message.role)}</span>}
                  </div>
                  <p className="whitespace-pre-wrap break-words text-sm text-[#dce7e0]">{message.content}</p>
                  {message.result && (
                    <div className="mt-3 space-y-2 border-t border-[#223029] pt-3">
                      <p className="text-xs text-[#a9bbb0]">{message.result.plan.rationale}</p>
                      {message.result.plan.steps.map((step) => (
                        <div key={step.index} className="rounded-lg border border-[#223029] bg-[#111815] p-2 text-xs">
                          <div className="font-medium text-[#dce7e0]">{step.index + 1}. {step.description}</div>
                          <div className="mt-1 font-mono text-[10px] text-emerald-300">{step.toolId}</div>
                        </div>
                      ))}
                      <div className="text-[10px] text-[#789084]">Run status: {message.result.status.replaceAll("_", " ")}</div>
                    </div>
                  )}
                </div>
              ))}
              {running && (
                <div className="mr-8 rounded-xl border border-[#223029] bg-[#0d1310] p-3">
                  <div className="mb-2 flex items-center gap-2 text-xs text-emerald-300"><Bot className="h-3.5 w-3.5" /> {chatMode === "chat" ? "AURA is thinking…" : "AURA is planning…"}</div>
                  <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words text-xs text-[#9fb3a7]">{stream || "Waiting for local model…"}</pre>
                  {runId && <p className="mt-2 text-[10px] text-[#60786b]">Run {runId}</p>}
                </div>
              )}
            </div>
          )}
        </div>
        {approvals.length > 0 && <section className="mt-4 rounded-lg border border-amber-500/25 bg-amber-500/5 p-3">
          <h3 className="mb-2 text-xs font-semibold text-amber-200">Pending tool approvals</h3>
          <p className="mb-3 text-[11px] leading-relaxed text-amber-100/80">Review the exact tool and arguments below before approving. Approval executes this step only; the originating plan remains paused and will not resume automatically.</p>
          <div className="space-y-3">{approvals.map((item) => <div key={item.id} className="rounded-lg border border-[#29372f] bg-[#0b110e] p-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="min-w-0">
                <div className="text-xs font-semibold text-[#dce7e0]">{item.tool_id}</div>
                <p className="mt-1 text-[11px] text-[#8ea198]">Risk: {item.risk_level} · Step: {item.step_index + 1}{item.run_id ? ` · Run: ${item.run_id}` : ""}</p>
                <p className="mt-1 text-[11px] text-[#b7c7bd]">{item.reason}</p>
              </div>
            </div>
            <div className="mt-3">
              <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-[#82968a]">Exact arguments</div>
              <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-md border border-[#26352d] bg-[#070b09] p-2 text-[11px] text-[#cbd9d0]">{formatApprovalArguments(item.args_json)}</pre>
            </div>
            <div className="mt-3 flex flex-wrap gap-2">
              <button type="button" onClick={() => void approveAndExecute(item.id)} className="rounded-md bg-emerald-500 px-2.5 py-1.5 text-[11px] font-semibold text-[#07100b]">Approve &amp; Execute This Step</button>
              <button type="button" onClick={() => void rejectApproval(item.id)} className="rounded-md border border-red-500/30 px-2.5 py-1.5 text-[11px] text-red-200">Reject</button>
            </div>
          </div>)}</div>
        </section>}
        {notice && <div role="status" className="mt-3 rounded-lg border border-amber-500/25 bg-amber-500/5 p-3 text-xs text-amber-100">{notice}</div>}
        {error && <div role="alert" className="mt-3 rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-200">{error}</div>}
        <form className="mt-4 flex gap-2 border-t border-[#1b2721] pt-4" onSubmit={(event) => { event.preventDefault(); void send(); }}>
          <textarea value={prompt} onChange={(event) => setPrompt(event.target.value)} disabled={running || loadingConversation} maxLength={4000} rows={2} placeholder={chatMode === "chat" ? "Message AURA… (Shift+Enter for a new line)" : "Describe what you want AURA to plan…"} className="min-h-11 flex-1 resize-y rounded-lg border border-[#26352d] bg-[#0a0f0c] px-3 py-2 text-sm text-[#e5eee8] outline-none placeholder:text-[#63766b] focus:border-emerald-500/50 disabled:opacity-50" />
          {running ? (
            <button type="button" onClick={() => void cancel()} disabled={cancelling} className="flex items-center gap-2 self-end rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-200 disabled:opacity-60"><Square className="h-3.5 w-3.5" /> {cancelling ? "Stopping…" : "Stop"}</button>
          ) : (
            <button type="submit" disabled={!prompt.trim() || loadingConversation} className="flex items-center gap-2 self-end rounded-lg bg-emerald-500 px-3 py-2 text-xs font-semibold text-[#07100b] hover:bg-emerald-400 disabled:cursor-not-allowed disabled:opacity-40"><Send className="h-3.5 w-3.5" /> Send</button>
          )}
        </form>
        <div className="mt-3 flex items-center gap-2 text-[10px] text-[#71877b]"><Terminal className="h-3 w-3" /> Local inference only · No cloud API keys · {chatMode === "chat" ? "Text-only; no tool execution" : "Rust-enforced permissions"}</div>
      </Card>
    </div>
  );
}
