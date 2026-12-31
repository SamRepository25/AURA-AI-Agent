import type { ReactNode } from "react";

interface EmptyStateProps {
  icon: ReactNode;
  title: string;
  description: string;
  action?: ReactNode;
}

export function EmptyState({ icon, title, description, action }: EmptyStateProps) {
  return (
    <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-[#223029] bg-[#0b100e]/60 px-6 py-10 text-center">
      <div className="mb-3 flex h-10 w-10 items-center justify-center rounded-lg border border-[#223029] bg-[#121a17] text-emerald-400/80">
        {icon}
      </div>
      <h3 className="text-sm font-medium text-[#e6ece9]">{title}</h3>
      <p className="mt-1 max-w-md text-xs leading-relaxed text-[#8fa198]">{description}</p>
      {action ? <div className="mt-4">{action}</div> : null}
    </div>
  );
}
