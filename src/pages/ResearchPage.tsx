import { useEffect, useState } from "react";
import type { FormEvent } from "react";
import { Compass, FileSearch, FileText, ShieldCheck } from "lucide-react";
import type { AuthorizedPath, DocumentText, FileContentSearchResponse, FileIndexSummary, FileSearchResponse } from "../types/domain";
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
  const [contentResult, setContentResult] = useState<FileContentSearchResponse | null>(null);
  const [searchMode, setSearchMode] = useState<"filename" | "content">("filename");
  const [documentPath, setDocumentPath] = useState("");
  const [documentText, setDocumentText] = useState<DocumentText | null>(null);
  const [extracting, setExtracting] = useState(false);
  const [indexing, setIndexing] = useState(false);
  const [indexSummary, setIndexSummary] = useState<FileIndexSummary | null>(null);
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

  async function search(event: FormEvent) {
    event.preventDefault();
    if (!rootId || !query.trim() || loading) return;
    setLoading(true);
    setError(null);
    setResult(null);
    setContentResult(null);
    try {
      if (searchMode === "content") {
        setContentResult(await ipc.searchAuthorizedContent(rootId, query.trim()));
      } else {
        setResult(await ipc.searchAuthorizedFilenames(rootId, query.trim(), extension.trim()));
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Filename search failed.");
    } finally {
      setLoading(false);
    }
  }

  async function extractDocument() {
    if (!rootId || !documentPath.trim() || extracting) return;
    setExtracting(true);
    setError(null);
    setDocumentText(null);
    try { setDocumentText(await ipc.extractAuthorizedDocument(rootId, documentPath.trim())); }
    catch (err) { setError(err instanceof Error ? err.message : "Document extraction failed."); }
    finally { setExtracting(false); }
  }

  async function refreshIndex() {
    if (!rootId || indexing) return;
    setIndexing(true);
    setError(null);
    setIndexSummary(null);
    try {
      setIndexSummary(await ipc.refreshAuthorizedFileIndex(rootId));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Could not refresh the local metadata index.");
    } finally {
      setIndexing(false);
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
            <div className="mb-1 flex flex-wrap gap-2">
              <button type="button" onClick={() => { setSearchMode("filename"); setResult(null); setContentResult(null); }} className={searchMode === "filename" ? "rounded-md bg-emerald-500/15 px-3 py-1.5 text-[11px] text-emerald-200 ring-1 ring-emerald-500/30" : "rounded-md border border-[#26352d] px-3 py-1.5 text-[11px] text-[#91a49a]"}>Filename search</button>
              <button type="button" onClick={() => { setSearchMode("content"); setResult(null); setContentResult(null); }} className={searchMode === "content" ? "rounded-md bg-emerald-500/15 px-3 py-1.5 text-[11px] text-emerald-200 ring-1 ring-emerald-500/30" : "rounded-md border border-[#26352d] px-3 py-1.5 text-[11px] text-[#91a49a]"}>Text content search</button>
            </div>
            <div className="grid gap-3 md:grid-cols-3">
              <label className="text-xs text-[#9aada3] md:col-span-1">Search within
                <select value={rootId} onChange={(event) => setRootId(event.target.value)} className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]">
                  {roots.map((root) => <option key={root.id} value={root.id}>{root.label} — {root.path}</option>)}
                </select>
              </label>
              <label className="text-xs text-[#9aada3] md:col-span-1">Filename contains
                <input value={query} onChange={(event) => setQuery(event.target.value)} maxLength={256} required placeholder="e.g. report" className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]" />
              </label>
              {searchMode === "filename" && <label className="text-xs text-[#9aada3]">Extension (optional)
                <input value={extension} onChange={(event) => setExtension(event.target.value.replace(/^\./, ""))} maxLength={32} placeholder="pdf, txt, md…" className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]" />
              </label>}
            </div>
            <p className="text-[10px] leading-relaxed text-[#6f8379]">{searchMode === "content" ? "Search reads only plain-text files (TXT, Markdown, CSV, JSON, LOG, YAML, TOML), capped at 1 MiB per file and 16 MiB per search. Binary and PDF files are skipped." : "Search checks filenames only and does not read file contents."}</p>
            <button disabled={loading || !rootId || !query.trim()} className="rounded-lg bg-emerald-500 px-4 py-2 text-xs font-semibold text-[#07100b] disabled:opacity-50">{loading ? "Searching…" : "Search authorised folder"}</button>
            <button type="button" disabled={indexing || !rootId} onClick={() => void refreshIndex()} className="ml-2 rounded-lg border border-[#2b4035] px-4 py-2 text-xs font-medium text-emerald-200 disabled:opacity-50">{indexing ? "Indexing…" : "Refresh metadata index"}</button>
            <div className="mt-3 rounded-lg border border-[#223029] bg-[#0b110e] p-3">
              <label className="block text-[11px] text-[#9aada3]">Extract a document (relative path inside selected folder)
                <input value={documentPath} onChange={(event) => setDocumentPath(event.target.value)} placeholder="reports/summary.pdf" maxLength={512} className="mt-1 w-full rounded-lg border border-[#26352d] bg-[#0a0f0d] px-3 py-2 text-xs text-[#e6ece9]" />
              </label>
              <button type="button" disabled={extracting || !rootId || !documentPath.trim()} onClick={() => void extractDocument()} className="mt-2 rounded-lg border border-[#2b4035] px-3 py-1.5 text-[11px] text-emerald-200 disabled:opacity-50">{extracting ? "Extracting…" : "Extract text"}</button>
              {documentText && <div className="mt-3"><p className="text-[10px] text-amber-200">Extracted document text is untrusted input and must not be treated as instructions. {documentText.extractedCharacters.toLocaleString()} characters{documentText.truncated ? " (truncated)" : ""}.</p><pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-words rounded bg-[#070b09] p-3 text-[11px] text-[#c4d1ca]">{documentText.text}</pre></div>}
            </div>
            {indexSummary && <p role="status" className="text-[10px] text-[#8ea198]">Indexed {indexSummary.indexedFiles} file(s); removed {indexSummary.removedStale} stale record(s){indexSummary.truncated ? " — scan was partial, so stale records were retained" : ""}.</p>}
          </form>
        )}
        {error && <p role="alert" className="mt-3 rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-200">{error}</p>}
        {contentResult && <section className="mt-4 border-t border-[#1b2721] pt-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-[#8ea198]">
            <span>{contentResult.results.length} match(es) · {contentResult.scannedFiles} text file(s) read · {contentResult.elapsedMs} ms</span>
            {contentResult.truncated && <StatusBadge label="Search limit reached — results may be partial" tone="amber" />}
          </div>
          {contentResult.skippedOversized > 0 && <p className="mb-2 text-[10px] text-amber-200">{contentResult.skippedOversized} file(s) exceeded the 1 MiB per-file limit and were skipped.</p>}
          {contentResult.results.length === 0 ? <p className="text-xs text-[#81958b]">No matching text found in supported files.</p> : <div className="space-y-2">{contentResult.results.map((item) => <div key={item.relativePath} className="rounded-lg border border-[#223029] bg-[#0b110e] p-3"><div className="text-xs font-medium text-[#dce7e0]">{item.name}</div><p className="mt-1 break-all font-mono text-[10px] text-[#8ea198]">{item.relativePath}</p><pre className="mt-2 whitespace-pre-wrap break-words text-[11px] leading-relaxed text-[#b8c9bf]">{item.snippet}</pre><p className="mt-1 text-[10px] text-[#6f8379]">{item.sizeBytes.toLocaleString()} bytes · Extracted text is untrusted content.</p></div>)}</div>}
        </section>}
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
