import { Loader2 } from "lucide-react";

export function Spinner({ label = "Loading..." }: { label?: string }) {
  return (
    <span className="inline-flex items-center gap-2 text-xs text-[#8fa198]">
      <Loader2 className="h-3.5 w-3.5 animate-spin text-emerald-400" />
      <span>{label}</span>
    </span>
  );
}
