import { useEffect, useState } from "react";
import { Compass, FileSearch, FileText, ShieldCheck } from "lucide-react";
import type { AuthorizedPath, FileSearchResponse } from "../types/domain";
import { ipc, isTauriRuntime } from "../services/ipc";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";

export function ResearchPage() {
  const [roots, setRoots] = useState<AuthorizedPath[]>([]);
  const [rootId, setRootId] = useState("");
  const [query, setQuery] = useState("");
  const [extension, setExtension] = useState("");
  const [result, setResult] = useState<FileSearchResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const desktop = isTauriRuntime();

  useEffect(() => {
    if (!desktop) return;
    void ipc.listAuthorizedPaths().then((items) => {
      setRoots(items);
      setRootId(items[0]?.id ?? "");
    }).catch((err) => setError(err instanceof Error ? err.message : "Could not load authorised folders."));
  }, [desktop]);

  async function search(event: React.FormEvent) {
    event.preventDefault();
    if (!rootId || !query.trim() || loading) return;
    setLoading(true);
    setError(null);
    setResult(null);
    try {
      setResult(await ipc.searchAuthorizedFilenames(rootId, query.trim(), extension.trim()));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Filename search failed.");
    } finally {
      setLoading(false);
    }
  }

  const planned = [
    { icon: FileText, title: "Document & PDF analysis", note: "Bounded extraction from selected authorised files; extracted text remains untrusted input." },
    { icon: ShieldCheck, title: "Root and traversal guards", note: "Rust revalidates the authorised root and skips symlinks and paths outside it." },
  ];

  return (
    <div className="space-y-5">
      <Card>
        <div className="mb-4 flex items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">Research &amp; File Intelligence</h2>
            <p className="text-xs text-[#7c9086]">Search only within folders you explicitly authorise in Settings.</p>
          </div>
          <StatusBadge label="Filename search available" tone="emerald" dot />
        </div>
        {!desktop ? (
          <EmptyState icon={<Compass className="h-5 w-5" />} title="Desktop backend required" description="Launch AURA in the Windows Tauri runtime to search authorised local folders. Browser preview does not access your filesystem." />
        ) : roots.length === 0 ? (
          <EmptyState icon={<ShieldCheck className="h-5 w-5" />} title="No authorised folders" description="Add a folder in Settings → Authorised Directories. AURA never silently scans the whole PC." />
        ) : (
          <form onSubmit={(event) => void search(event)} className="space-y-3">
            <div className="grid gap-3 md:grid-cols-3">
              <label className="text-xs text-[#9aada3] md:col-span-1">Search within
                <select value={rootId} onChange={(event) => setRootId(event.target.value)} className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]">
                  {roots.map((root) => <option key={root.id} value={root.id}>{root.label} — {root.path}</option>)}
                </select>
              </label>
              <label className="text-xs text-[#9aada3] md:col-span-1">Filename contains
                <input value={query} onChange={(event) => setQuery(event.target.value)} maxLength={256} required placeholder="e.g. report" className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]" />
              </label>
              <label className="text-xs text-[#9aada3]">Extension (optional)
                <input value={extension} onChange={(event) => setExtension(event.target.value.replace(/^\./, ""))} maxLength={32} placeholder="pdf, txt, md…" className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]" />
              </label>
            </div>
            <button disabled={loading || !rootId || !query.trim()} className="rounded-lg bg-emerald-500 px-4 py-2 text-xs font-semibold text-[#07100b] disabled:opacity-50">{loading ? "Searching…" : "Search authorised folder"}</button>
          </form>
        )}
        {error && <p role="alert" className="mt-3 rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-200">{error}</p>}
        {result && <section className="mt-4 border-t border-[#1b2721] pt-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-[#8ea198]">
            <span>{result.results.length} result(s) · {result.scannedEntries} entries checked · {result.elapsedMs} ms</span>
            {result.truncated && <StatusBadge label="Search limit reached — results may be partial" tone="amber" />}
          </div>
          {result.results.length === 0 ? <p className="text-xs text-[#81958b]">No matching filenames found in this authorised folder.</p> : (
            <div className="space-y-2">{result.results.map((item) => <div key={item.relativePath} className="rounded-lg border border-[#223029] bg-[#0b110e] p-3">
              <div className="flex items-center gap-2 text-xs font-medium text-[#dce7e0]"><FileSearch className="h-3.5 w-3.5 text-emerald-400" />{item.name}</div>
              <p className="mt-1 break-all font-mono text-[10px] text-[#8ea198]">{item.relativePath}</p>
              <p className="mt-1 text-[10px] text-[#6f8379]">{item.sizeBytes.toLocaleString()} bytes{item.modifiedAt ? ` · Modified ${new Date(item.modifiedAt).toLocaleString()}` : ""}</p>
            </div>)}</div>
          )}
        </section>}
      </Card>
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        {planned.map((item) => { const Icon = item.icon; return <Card key={item.title} className="space-y-2"><Icon className="h-4 w-4 text-emerald-400" /><h3 className="text-xs font-semibold text-[#e6ece9]">{item.title}</h3><p className="text-[11px] leading-relaxed text-[#7e9288]">{item.note}</p></Card>; })}
      </div>
    </div>
  );
}
