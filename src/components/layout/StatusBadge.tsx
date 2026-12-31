import type { ImplementationStatus } from "../../types/domain";

type Tone = "emerald" | "amber" | "red" | "slate";

const TONE_CLASSES: Record<Tone, string> = {
  emerald: "border-emerald-500/30 bg-emerald-500/10 text-emerald-300",
  amber: "border-amber-500/30 bg-amber-500/10 text-amber-300",
  red: "border-red-500/35 bg-red-500/10 text-red-300",
  slate: "border-[#26352e] bg-[#141d19] text-[#9eb0a7]",
};

export function StatusBadge({
  label,
  tone = "slate",
  dot = false,
}: {
  label: string;
  tone?: Tone;
  dot?: boolean;
}) {
  const dotClass =
    tone === "emerald"
      ? "bg-emerald-400"
      : tone === "amber"
        ? "bg-amber-400"
        : tone === "red"
          ? "bg-red-400"
          : "bg-[#6c7f76]";

  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-medium tracking-wide ${TONE_CLASSES[tone]}`}
    >
      {dot ? <span className={`h-1.5 w-1.5 rounded-full ${dotClass}`} /> : null}
      {label}
    </span>
  );
}

export function ImplementationBadge({ status }: { status: ImplementationStatus }) {
  if (status === "implemented") {
    return <StatusBadge label="Implemented" tone="emerald" dot />;
  }
  if (status === "partial") {
    return <StatusBadge label="Partial" tone="amber" dot />;
  }
  return <StatusBadge label="Planned" tone="slate" dot />;
}
