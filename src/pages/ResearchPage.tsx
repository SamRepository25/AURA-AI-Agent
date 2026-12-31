import { Compass, FileSearch, FileText, ShieldCheck } from "lucide-react";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";

export function ResearchPage() {
  const planned = [
    {
      icon: FileSearch,
      title: "Authorised Filename & Extension Search",
      note: "Searches strictly inside user-selected directories — never silently scans the entire PC.",
    },
    {
      icon: FileText,
      title: "Local Document & PDF Analysis",
      note: "Extracts text from selected files and treats all document contents as untrusted input.",
    },
    {
      icon: ShieldCheck,
      title: "Path Traversal & Root Guards",
      note: "Already enforced in Rust (`FileIntelligence::validate_candidate_dir`).",
    },
  ];

  return (
    <div className="space-y-5">
      <Card>
        <div className="mb-4 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-[#eff4f1]">
              Research &amp; File Intelligence
            </h2>
            <p className="text-xs text-[#7c9086]">
              Scoped strictly to user-authorised local folders
            </p>
          </div>
          <StatusBadge label="Indexing Planned (M3)" tone="amber" dot />
        </div>

        <EmptyState
          icon={<Compass className="h-5 w-5" />}
          title="Document indexing is scheduled for Milestone 3"
          description="You can already register authorised directories in Settings. File search, content search, and PDF parsing will run exclusively within those approved paths."
        />
      </Card>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        {planned.map((item) => {
          const Icon = item.icon;
          return (
            <Card key={item.title} className="space-y-2">
              <Icon className="h-4 w-4 text-emerald-400" />
              <h3 className="text-xs font-semibold text-[#e6ece9]">{item.title}</h3>
              <p className="text-[11px] leading-relaxed text-[#7e9288]">{item.note}</p>
            </Card>
          );
        })}
      </div>
    </div>
  );
}
