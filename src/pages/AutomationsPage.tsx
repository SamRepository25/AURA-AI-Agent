import { Workflow } from "lucide-react";
import { StatusBadge } from "../components/layout/StatusBadge";
import { Card } from "../components/ui/Card";
import { EmptyState } from "../components/ui/EmptyState";

export function AutomationsPage() {
  return (
    <Card>
      <div className="mb-4 flex items-center justify-between">
        <div>
          <h2 className="text-sm font-semibold text-[#eff4f1]">Automations</h2>
          <p className="text-xs text-[#7c9086]">
            Scheduled and rule-based local workflows
          </p>
        </div>
        <StatusBadge label="Planned (Milestone 3)" tone="slate" dot />
      </div>

      <EmptyState
        icon={<Workflow className="h-5 w-5" />}
        title="Automation engine not yet active"
        description="Automations will build on the verified Task Engine, Permission Engine, and Verification Engine so recurring local tasks always enforce explicit permissions and respect Emergency Stop. No background schedulers are running in Milestone 1."
      />
    </Card>
  );
}
