import { useCallback, useEffect, useState } from "react";
import type { FormEvent } from "react";
import { CheckSquare, Plus, Trash2 } from "lucide-react";
import type { TaskRecord } from "../types/domain";
import { TaskFormSchema } from "../types/validation";
import { ipc } from "../services/ipc";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";
import { ErrorBanner } from "../components/ui/ErrorBanner";
import { Spinner } from "../components/ui/Spinner";

interface TasksPageProps {
  desktopConnected: boolean;
  onChanged: () => void;
}

const STATUS_OPTIONS: TaskRecord["status"][] = [
  "pending",
  "awaiting_approval",
  "running",
  "completed",
  "failed",
  "cancelled",
];

export function TasksPage({ desktopConnected, onChanged }: TasksPageProps) {
  const [tasks, setTasks] = useState<TaskRecord[]>([]);
  const [loading, setLoading] = useState(desktopConnected);
  const [error, setError] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const loadTasks = useCallback(async () => {
    if (!desktopConnected) {
      setLoading(false);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const list = await ipc.listTasks();
      setTasks(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load tasks.");
    } finally {
      setLoading(false);
    }
  }, [desktopConnected]);

  useEffect(() => {
    void loadTasks();
  }, [loadTasks]);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    setError(null);

    const parsed = TaskFormSchema.safeParse({ title, description });
    if (!parsed.success) {
      setError(parsed.error.issues[0]?.message ?? "Invalid task input.");
      return;
    }
    if (!desktopConnected) {
      setError("Creating persistent tasks requires the Tauri desktop runtime.");
      return;
    }

    setSubmitting(true);
    try {
      await ipc.createTask(parsed.data.title, parsed.data.description);
      setTitle("");
      setDescription("");
      await loadTasks();
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create task.");
    } finally {
      setSubmitting(false);
    }
  }

  async function handleStatusChange(id: string, status: TaskRecord["status"]) {
    setError(null);
    try {
      await ipc.updateTaskStatus(id, status);
      await loadTasks();
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to update task status.");
    }
  }

  async function handleDelete(id: string) {
    setError(null);
    try {
      await ipc.deleteTask(id);
      await loadTasks();
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to delete task.");
    }
  }

  return (
    <div className="space-y-5">
      {error ? <ErrorBanner message={error} onDismiss={() => setError(null)} /> : null}

      <Card>
        <div className="mb-4 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">New Task Record</h2>
            <p className="text-xs text-[#7c9086]">
              Stored in local SQLite; autonomous multi-step execution arrives in Milestone 2
            </p>
          </div>
          <StatusBadge label="CRUD Implemented" tone="emerald" dot />
        </div>

        <form onSubmit={handleSubmit} className="space-y-3">
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            <div>
              <label
                htmlFor="task-title"
                className="mb-1 block text-xs font-medium text-[#b5c5bd]"
              >
                Title
              </label>
              <input
                id="task-title"
                type="text"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="e.g. Review authorised Downloads folder"
                className="w-full rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9] placeholder:text-[#586b62] focus:border-emerald-500/50 focus:outline-none"
              />
            </div>
            <div>
              <label
                htmlFor="task-desc"
                className="mb-1 block text-xs font-medium text-[#b5c5bd]"
              >
                Details (optional)
              </label>
              <input
                id="task-desc"
                type="text"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Context or acceptance criteria"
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
            <span>{submitting ? "Saving..." : "Add Task"}</span>
          </button>
        </form>
      </Card>

      <Card>
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-sm font-semibold text-[#eff4f1]">
            Tracked Tasks ({tasks.length})
          </h2>
          {loading ? <Spinner label="Loading tasks..." /> : null}
        </div>

        {tasks.length === 0 ? (
          <EmptyState
            icon={<CheckSquare className="h-5 w-5" />}
            title="No tasks yet"
            description={
              desktopConnected
                ? "Create a task above to persist it in local SQLite and track its status."
                : "Connect the Tauri desktop backend (`npm run tauri dev`) to load and create persistent tasks."
            }
          />
        ) : (
          <ul className="divide-y divide-[#1a2520]">
            {tasks.map((task) => (
              <li
                key={task.id}
                className="flex flex-wrap items-center justify-between gap-3 py-3 text-xs"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium text-[#e6ece9]">{task.title}</span>
                    <StatusBadge label={task.autonomyMode} tone="slate" />
                  </div>
                  {task.description ? (
                    <p className="mt-1 text-[#82968c]">{task.description}</p>
                  ) : null}
                </div>

                <div className="flex items-center gap-2">
                  <select
                    aria-label={`Status for ${task.title}`}
                    value={task.status}
                    onChange={(e) =>
                      void handleStatusChange(
                        task.id,
                        e.target.value as TaskRecord["status"]
                      )
                    }
                    className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-2.5 py-1.5 font-mono text-[11px] text-[#dce5e0]"
                  >
                    {STATUS_OPTIONS.map((status) => (
                      <option key={status} value={status}>
                        {status}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    onClick={() => void handleDelete(task.id)}
                    aria-label={`Delete task ${task.title}`}
                    className="rounded-lg border border-[#223029] p-1.5 text-[#889b92] transition hover:border-red-500/40 hover:bg-red-500/10 hover:text-red-300"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
