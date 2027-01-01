import { useCallback, useEffect, useState } from "react";
import type { FormEvent } from "react";
import { Brain, Check, Download, Edit3, Plus, Search, Trash2, X } from "lucide-react";
import type { MemoryRecord } from "../types/domain";
import { MemoryFormSchema } from "../types/validation";
import { ipc } from "../services/ipc";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";
import { ErrorBanner } from "../components/ui/ErrorBanner";
import { Spinner } from "../components/ui/Spinner";

interface MemoryPageProps {
  desktopConnected: boolean;
  onChanged: () => void;
}

const CATEGORIES: MemoryRecord["category"][] = [
  "preference",
  "fact",
  "workflow",
  "project",
  "other",
];

export function MemoryPage({ desktopConnected, onChanged }: MemoryPageProps) {
  const [memories, setMemories] = useState<MemoryRecord[]>([]);
  const [loading, setLoading] = useState(desktopConnected);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");

  const [category, setCategory] = useState<MemoryRecord["category"]>("preference");
  const [content, setContent] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editCategory, setEditCategory] = useState<MemoryRecord["category"]>("preference");
  const [editContent, setEditContent] = useState("");
  const [editApproved, setEditApproved] = useState(true);

  const loadMemories = useCallback(async () => {
    if (!desktopConnected) {
      setLoading(false);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const list = await ipc.listMemories();
      setMemories(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load memories.");
    } finally {
      setLoading(false);
    }
  }, [desktopConnected]);

  useEffect(() => {
    void loadMemories();
  }, [loadMemories]);

  async function handleCreate(event: FormEvent) {
    event.preventDefault();
    setError(null);

    const parsed = MemoryFormSchema.safeParse({ category, content });
    if (!parsed.success) {
      setError(parsed.error.issues[0]?.message ?? "Invalid memory input.");
      return;
    }
    if (!desktopConnected) {
      setError("Saving memories requires the Tauri desktop runtime and SQLite.");
      return;
    }

    setSubmitting(true);
    try {
      await ipc.createMemory(parsed.data.category, parsed.data.content);
      setContent("");
      await loadMemories();
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to save memory.");
    } finally {
      setSubmitting(false);
    }
  }

  function exportMemories() {
    const payload = JSON.stringify({
      format: "aura-memory-export",
      version: 1,
      exportedAt: new Date().toISOString(),
      memories,
    }, null, 2);
    const url = URL.createObjectURL(new Blob([payload], { type: "application/json" }));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = `aura-memories-${new Date().toISOString().slice(0, 10)}.json`;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    URL.revokeObjectURL(url);
  }

  function startEdit(rec: MemoryRecord) {
    setEditingId(rec.id);
    setEditCategory(rec.category);
    setEditContent(rec.content);
    setEditApproved(rec.approved);
  }

  async function saveEdit(id: string) {
    setError(null);
    const parsed = MemoryFormSchema.safeParse({
      category: editCategory,
      content: editContent,
    });
    if (!parsed.success) {
      setError(parsed.error.issues[0]?.message ?? "Invalid memory input.");
      return;
    }

    try {
      await ipc.updateMemory(id, parsed.data.category, parsed.data.content, editApproved);
      setEditingId(null);
      await loadMemories();
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to update memory.");
    }
  }

  async function handleDelete(id: string) {
    setError(null);
    try {
      await ipc.deleteMemory(id);
      await loadMemories();
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to delete memory.");
    }
  }

  return (
    <div className="space-y-5">
      {error ? <ErrorBanner message={error} onDismiss={() => setError(null)} /> : null}

      <Card>
        <div className="mb-4 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">Add User Memory</h2>
            <p className="text-xs text-[#7c9086]">
              Fully user-controlled persistent context stored locally in SQLite
            </p>
          </div>
          <StatusBadge label="Implemented" tone="emerald" dot />
        </div>

        <form onSubmit={handleCreate} className="space-y-3">
          <div className="grid grid-cols-1 gap-3 md:grid-cols-4">
            <div>
              <label
                htmlFor="memory-category"
                className="mb-1 block text-xs font-medium text-[#b5c5bd]"
              >
                Category
              </label>
              <select
                id="memory-category"
                value={category}
                onChange={(e) => setCategory(e.target.value as MemoryRecord["category"])}
                className="w-full rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]"
              >
                {CATEGORIES.map((cat) => (
                  <option key={cat} value={cat}>
                    {cat}
                  </option>
                ))}
              </select>
            </div>
            <div className="md:col-span-3">
              <label
                htmlFor="memory-content"
                className="mb-1 block text-xs font-medium text-[#b5c5bd]"
              >
                Memory Statement
              </label>
              <input
                id="memory-content"
                type="text"
                value={content}
                onChange={(e) => setContent(e.target.value)}
                placeholder="e.g. Prefer concise technical summaries with file links."
                className="w-full rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9] placeholder:text-[#586b62] focus:border-emerald-500/50 focus:outline-none"
              />
            </div>
          </div>

          <button
            type="submit"
            disabled={submitting}
            className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-3.5 py-2 text-xs font-medium text-emerald-200 transition hover:bg-emerald-500/25 disabled:opacity-50"
          >
            <Plus className="h-3.5 w-3.5" />
            <span>{submitting ? "Saving..." : "Save Memory"}</span>
          </button>
        </form>
      </Card>

      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-sm font-semibold text-[#eff4f1]">Saved Memories ({memories.length})</h2>
          <div className="flex flex-wrap items-center gap-2">
            <label className="relative">
              <Search className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#71857a]" />
              <input aria-label="Filter memories" value={filter} onChange={(event) => setFilter(event.target.value)} placeholder="Filter memories…" className="w-44 rounded-lg border border-[#223029] bg-[#0a0f0d] py-1.5 pl-7 pr-2 text-[11px] text-[#e6ece9]" />
            </label>
            <button type="button" disabled={!desktopConnected || memories.length === 0} onClick={exportMemories} className="inline-flex items-center gap-1.5 rounded-lg border border-[#223029] px-2.5 py-1.5 text-[11px] text-[#a9bbb0] disabled:opacity-40"><Download className="h-3.5 w-3.5" /> Export JSON</button>
            {loading ? <Spinner label="Loading memories..." /> : null}
          </div>
        </div>

        {memories.length === 0 ? (
          <EmptyState
            icon={<Brain className="h-5 w-5" />}
            title="No memories stored yet"
            description={
              desktopConnected
                ? "Add a memory above. You can review, edit, approve, or delete every record at any time."
                : "Memory storage requires the Tauri desktop runtime (`npm run tauri dev`)."
            }
          />
        ) : (
          <ul className="divide-y divide-[#1a2520]">
            {memories.filter((rec) => `${rec.category} ${rec.content} ${rec.source}`.toLowerCase().includes(filter.trim().toLowerCase())).map((rec) => {
              const isEditing = editingId === rec.id;
              return (
                <li key={rec.id} className="py-3 text-xs">
                  {isEditing ? (
                    <div className="space-y-2.5">
                      <div className="grid grid-cols-1 gap-2 md:grid-cols-4">
                        <select
                          aria-label="Edit category"
                          value={editCategory}
                          onChange={(e) =>
                            setEditCategory(e.target.value as MemoryRecord["category"])
                          }
                          className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-2.5 py-1.5 text-xs text-[#e6ece9]"
                        >
                          {CATEGORIES.map((cat) => (
                            <option key={cat} value={cat}>
                              {cat}
                            </option>
                          ))}
                        </select>
                        <input
                          aria-label="Edit memory content"
                          type="text"
                          value={editContent}
                          onChange={(e) => setEditContent(e.target.value)}
                          className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-2.5 py-1.5 text-xs text-[#e6ece9] md:col-span-3"
                        />
                      </div>
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <label className="inline-flex items-center gap-2 text-[#a8bbb1]">
                          <input
                            type="checkbox"
                            checked={editApproved}
                            onChange={(e) => setEditApproved(e.target.checked)}
                            className="accent-emerald-500"
                          />
                          Approved for agent context
                        </label>
                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            onClick={() => void saveEdit(rec.id)}
                            className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-2.5 py-1 text-emerald-200 hover:bg-emerald-500/25"
                          >
                            <Check className="h-3.5 w-3.5" /> Save
                          </button>
                          <button
                            type="button"
                            onClick={() => setEditingId(null)}
                            className="inline-flex items-center gap-1 rounded-lg border border-[#223029] px-2.5 py-1 text-[#9cb0a6] hover:bg-[#17211d]"
                          >
                            <X className="h-3.5 w-3.5" /> Cancel
                          </button>
                        </div>
                      </div>
                    </div>
                  ) : (
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0 space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <StatusBadge label={rec.category} tone="slate" />
                          <StatusBadge
                            label={rec.approved ? "approved" : "unapproved"}
                            tone={rec.approved ? "emerald" : "amber"}
                          />
                        </div>
                        <p className="text-[#dce5e0]">{rec.content}</p>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => startEdit(rec)}
                          aria-label="Edit memory"
                          className="rounded-lg border border-[#223029] p-1.5 text-[#889b92] transition hover:border-emerald-500/40 hover:text-emerald-300"
                        >
                          <Edit3 className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => void handleDelete(rec.id)}
                          aria-label="Delete memory"
                          className="rounded-lg border border-[#223029] p-1.5 text-[#889b92] transition hover:border-red-500/40 hover:bg-red-500/10 hover:text-red-300"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </Card>
    </div>
  );
}
