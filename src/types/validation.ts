import { z } from "zod";

export const AutonomyModeSchema = z.enum(["ASK", "ASSIST", "AUTONOMOUS"]);

export const MemoryCategorySchema = z.enum([
  "preference",
  "fact",
  "workflow",
  "project",
  "other",
]);

export const TaskStatusSchema = z.enum([
  "pending",
  "awaiting_approval",
  "running",
  "completed",
  "failed",
  "cancelled",
]);

export const LocalEndpointSchema = z
  .string()
  .trim()
  .min(1, "Ollama endpoint is required.")
  .refine(
    (value) => {
      const lower = value.toLowerCase();
      return (
        lower.startsWith("http://127.0.0.1") ||
        lower.startsWith("http://localhost") ||
        lower.startsWith("http://[::1]")
      );
    },
    {
      message:
        "Only local loopback endpoints (http://127.0.0.1 or http://localhost) are permitted.",
    }
  );

export const SettingsFormSchema = z.object({
  autonomyMode: AutonomyModeSchema,
  ollamaEndpoint: LocalEndpointSchema,
  selectedModel: z.string().trim().max(120),
  confirmDestructive: z.boolean(),
});

export const MemoryFormSchema = z.object({
  category: MemoryCategorySchema,
  content: z
    .string()
    .trim()
    .min(1, "Memory content cannot be empty.")
    .max(2000, "Memory content must be 2000 characters or fewer."),
});

export const TaskFormSchema = z.object({
  title: z
    .string()
    .trim()
    .min(1, "Task title is required.")
    .max(160, "Task title must be 160 characters or fewer."),
  description: z
    .string()
    .trim()
    .max(4000, "Task description must be 4000 characters or fewer."),
});

export const AuthorizedPathFormSchema = z.object({
  path: z
    .string()
    .trim()
    .min(1, "Directory path is required.")
    .refine((value) => !value.split(/[\\/]/).includes(".."), {
      message: "Path traversal segments ('..') are not allowed.",
    })
    .refine(
      (value) => /^[a-zA-Z]:[\\/]/.test(value) || value.startsWith("/"),
      {
        message: "Provide an absolute directory path (e.g. D:\\Documents\\Notes).",
      }
    ),
  label: z.string().trim().max(80),
  readOnly: z.boolean(),
});

export function parseIpcError(err: unknown): string {
  if (typeof err === "string") {
    try {
      const parsed = JSON.parse(err) as { code?: string; message?: string };
      if (parsed && typeof parsed.message === "string") {
        return parsed.code ? `[${parsed.code}] ${parsed.message}` : parsed.message;
      }
    } catch {
      return err;
    }
    return err;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return "An unexpected error occurred.";
}
