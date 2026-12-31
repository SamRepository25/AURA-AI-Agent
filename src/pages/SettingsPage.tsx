import { useCallback, useEffect, useState } from "react";
import type { FormEvent } from "react";
import { FolderPlus, Save, Trash2 } from "lucide-react";
import type { AuthorizedPath, AutonomyMode, DashboardSnapshot } from "../types/domain";
import { AuthorizedPathFormSchema } from "../types/validation";
import { ipc } from "../services/ipc";
import { saveAppSettings } from "../services/settings";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { ErrorBanner } from "../components/ui/ErrorBanner";

interface SettingsPageProps {
  snapshot: DashboardSnapshot;
  desktopConnected: boolean;
  onSaved: () => void;
  onProbeOllama: (endpointOverride?: string) => void;
}

export function SettingsPage({
  snapshot,
  desktopConnected,
  onSaved,
  onProbeOllama,
}: SettingsPageProps) {
  const [autonomyMode, setAutonomyMode] = useState<AutonomyMode>(
    snapshot.settings.autonomyMode
  );
  const [ollamaEndpoint, setOllamaEndpoint] = useState(snapshot.settings.ollamaEndpoint);
  const [selectedModel, setSelectedModel] = useState(snapshot.settings.selectedModel);
  const [confirmDestructive, setConfirmDestructive] = useState(
    snapshot.settings.confirmDestructive
  );

  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const [paths, setPaths] = useState<AuthorizedPath[]>([]);
  const [newPath, setNewPath] = useState("");
  const [newLabel, setNewLabel] = useState("");
  const [newReadOnly, setNewReadOnly] = useState(true);

  useEffect(() => {
    setAutonomyMode(snapshot.settings.autonomyMode);
    setOllamaEndpoint(snapshot.settings.ollamaEndpoint);
    setSelectedModel(snapshot.settings.selectedModel);
    setConfirmDestructive(snapshot.settings.confirmDestructive);
  }, [snapshot.settings]);

  const loadPaths = useCallback(async () => {
    if (!desktopConnected) return;
    try {
      const list = await ipc.listAuthorizedPaths();
      setPaths(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load authorised paths.");
    }
  }, [desktopConnected]);

  useEffect(() => {
    void loadPaths();
  }, [loadPaths]);

  async function handleSaveSettings(event: FormEvent) {
    event.preventDefault();
    setError(null);
    setNotice(null);

    if (!desktopConnected) {
      setError("Persisting settings requires the Tauri desktop runtime and SQLite.");
      return;
    }

    setSaving(true);
    try {
      await saveAppSettings({
        autonomyMode,
        ollamaEndpoint,
        selectedModel,
        confirmDestructive,
      });
      setNotice("Settings saved locally to SQLite.");
      onSaved();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to save settings.");
    } finally {
      setSaving(false);
    }
  }

  async function handleAddPath(event: FormEvent) {
    event.preventDefault();
    setError(null);
    setNotice(null);

    const parsed = AuthorizedPathFormSchema.safeParse({
      path: newPath,
      label: newLabel,
      readOnly: newReadOnly,
    });
    if (!parsed.success) {
      setError(parsed.error.issues[0]?.message ?? "Invalid directory path.");
      return;
    }
    if (!desktopConnected) {
      setError("Authorising directories requires the Tauri desktop runtime.");
      return;
    }

    try {
      await ipc.addAuthorizedPath(parsed.data.path, parsed.data.label, parsed.data.readOnly);
      setNewPath("");
      setNewLabel("");
      setNotice("Authorised directory added.");
      await loadPaths();
      onSaved();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to add directory.");
    }
  }

  async function handleRemovePath(id: string) {
    setError(null);
    try {
      await ipc.removeAuthorizedPath(id);
      await loadPaths();
      onSaved();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to remove directory.");
    }
  }

  return (
    <div className="space-y-5">
      {error ? <ErrorBanner message={error} onDismiss={() => setError(null)} /> : null}
      {notice ? (
        <div
          role="status"
          className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-200"
        >
          {notice}
        </div>
      ) : null}

      <Card>
        <div className="mb-4 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">
              Agent &amp; Local AI Configuration
            </h2>
            <p className="text-xs text-[#7c9086]">
              Strictly local loopback endpoints — zero cloud keys stored or required
            </p>
          </div>
          <StatusBadge
            label={desktopConnected ? "SQLite Backed" : "Preview Only"}
            tone={desktopConnected ? "emerald" : "amber"}
            dot
          />
        </div>

        <form onSubmit={handleSaveSettings} className="space-y-4">
          <fieldset>
            <legend className="mb-2 text-xs font-medium text-[#b5c5bd]">
              Autonomy Mode
            </legend>
            <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
              {(
                [
                  {
                    mode: "ASK",
                    desc: "Answer questions and draft plans only. Zero actions executed.",
                  },
                  {
                    mode: "ASSIST",
                    desc: "Plan and execute permitted tasks with explicit user approval.",
                  },
                  {
                    mode: "AUTONOMOUS",
                    desc: "Run permitted low-risk tasks independently. High-risk still prompts.",
                  },
                ] as const
              ).map((opt) => (
                <label
                  key={opt.mode}
                  className={`cursor-pointer rounded-lg border p-3 text-xs transition ${
                    autonomyMode === opt.mode
                      ? "border-emerald-500/50 bg-emerald-500/10 text-[#eff4f1]"
                      : "border-[#223029] bg-[#0a0f0d] text-[#9ab0a5] hover:border-[#2f4239]"
                  }`}
                >
                  <div className="flex items-center gap-2">
                    <input
                      type="radio"
                      name="autonomyMode"
                      value={opt.mode}
                      checked={autonomyMode === opt.mode}
                      onChange={() => setAutonomyMode(opt.mode)}
                      className="accent-emerald-500"
                    />
                    <span className="font-mono font-semibold">{opt.mode}</span>
                  </div>
                  <p className="mt-1.5 text-[11px] leading-relaxed text-[#7e9288]">
                    {opt.desc}
                  </p>
                </label>
              ))}
            </div>
          </fieldset>

          <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
            <div>
              <label
                htmlFor="ollama-endpoint"
                className="mb-1 block text-xs font-medium text-[#b5c5bd]"
              >
                Local Ollama Endpoint
              </label>
              <div className="flex gap-2">
                <input
                  id="ollama-endpoint"
                  type="url"
                  value={ollamaEndpoint}
                  onChange={(e) => setOllamaEndpoint(e.target.value)}
                  className="w-full rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 font-mono text-xs text-[#e6ece9] focus:border-emerald-500/50 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={() => onProbeOllama(ollamaEndpoint)}
                  className="shrink-0 rounded-lg border border-[#223029] bg-[#111815] px-3 py-2 text-xs text-[#b7c7bf] hover:bg-[#18221e]"
                >
                  Test
                </button>
              </div>
            </div>

            <div>
              <label
                htmlFor="selected-model"
                className="mb-1 block text-xs font-medium text-[#b5c5bd]"
              >
                Selected Local Model
              </label>
              {snapshot.ollama.models.length > 0 ? (
                <select
                  id="selected-model"
                  value={selectedModel}
                  onChange={(e) => setSelectedModel(e.target.value)}
                  className="w-full rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 font-mono text-xs text-[#e6ece9]"
                >
                  <option value="">(None selected)</option>
                  {snapshot.ollama.models.map((m) => (
                    <option key={m.name} value={m.name}>
                      {m.name}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  id="selected-model"
                  type="text"
                  value={selectedModel}
                  onChange={(e) => setSelectedModel(e.target.value)}
                  placeholder="No local models detected yet"
                  className="w-full rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 font-mono text-xs text-[#e6ece9] placeholder:text-[#586b62]"
                />
              )}
            </div>
          </div>

          <label className="inline-flex items-center gap-2 text-xs text-[#b5c5bd]">
            <input
              type="checkbox"
              checked={confirmDestructive}
              onChange={(e) => setConfirmDestructive(e.target.checked)}
              className="accent-emerald-500"
            />
            Always confirm destructive, external communication, and system-sensitive actions
          </label>

          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[#1a2520] pt-4">
            <p className="truncate font-mono text-[11px] text-[#70847a]">
              DB: {snapshot.settings.dbPath}
            </p>
            <button
              type="submit"
              disabled={saving}
              className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-4 py-2 text-xs font-medium text-emerald-200 transition hover:bg-emerald-500/25 disabled:opacity-50"
            >
              <Save className="h-3.5 w-3.5" />
              <span>{saving ? "Saving..." : "Save Settings"}</span>
            </button>
          </div>
        </form>
      </Card>

      <Card>
        <div className="mb-4">
          <h2 className="text-sm font-semibold text-[#eff4f1]">
            Authorised Directories
          </h2>
          <p className="text-xs text-[#7c9086]">
            AURA never silently scans your entire computer — File Intelligence is strictly restricted to these paths
          </p>
        </div>

        <form onSubmit={handleAddPath} className="mb-4 grid grid-cols-1 gap-3 md:grid-cols-12">
          <input
            aria-label="Absolute directory path"
            type="text"
            value={newPath}
            onChange={(e) => setNewPath(e.target.value)}
            placeholder="e.g. D:\Documents\Projects"
            className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 font-mono text-xs text-[#e6ece9] placeholder:text-[#586b62] md:col-span-5"
          />
          <input
            aria-label="Directory label"
            type="text"
            value={newLabel}
            onChange={(e) => setNewLabel(e.target.value)}
            placeholder="Label (optional)"
            className="rounded-lg border border-[#223029] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9] placeholder:text-[#586b62] md:col-span-3"
          />
          <label className="flex items-center gap-2 text-xs text-[#9fb2a8] md:col-span-2">
            <input
              type="checkbox"
              checked={newReadOnly}
              onChange={(e) => setNewReadOnly(e.target.checked)}
              className="accent-emerald-500"
            />
            Read-only
          </label>
          <button
            type="submit"
            className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-3 py-2 text-xs font-medium text-emerald-200 hover:bg-emerald-500/25 md:col-span-2"
          >
            <FolderPlus className="h-3.5 w-3.5" /> Add
          </button>
        </form>

        {paths.length === 0 ? (
          <p className="rounded-lg border border-dashed border-[#223029] bg-[#0a0e0d] px-4 py-4 text-xs text-[#7c9086]">
            No directories authorised yet.
          </p>
        ) : (
          <ul className="divide-y divide-[#18231e]">
            {paths.map((item) => (
              <li
                key={item.id}
                className="flex items-center justify-between gap-3 py-2.5 text-xs"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-medium text-[#e6ece9]">{item.label}</span>
                    <StatusBadge
                      label={item.readOnly ? "Read-only" : "Read/Write"}
                      tone={item.readOnly ? "emerald" : "amber"}
                    />
                  </div>
                  <p className="truncate font-mono text-[11px] text-[#7c9086]">
                    {item.path}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void handleRemovePath(item.id)}
                  aria-label={`Remove ${item.label}`}
                  className="rounded-lg border border-[#223029] p-1.5 text-[#889b92] hover:border-red-500/40 hover:bg-red-500/10 hover:text-red-300"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
