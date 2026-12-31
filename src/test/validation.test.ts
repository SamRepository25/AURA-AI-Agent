import { describe, expect, it } from "vitest";
import {
  AuthorizedPathFormSchema,
  LocalEndpointSchema,
  MemoryFormSchema,
  SettingsFormSchema,
  TaskFormSchema,
  parseIpcError,
} from "../types/validation";

describe("Security & validation schemas", () => {
  it("accepts loopback Ollama endpoints and rejects remote/cloud endpoints", () => {
    expect(LocalEndpointSchema.safeParse("http://127.0.0.1:11434").success).toBe(true);
    expect(LocalEndpointSchema.safeParse("http://localhost:11434").success).toBe(true);
    expect(LocalEndpointSchema.safeParse("https://api.openai.com/v1").success).toBe(false);
    expect(LocalEndpointSchema.safeParse("http://192.168.1.25:11434").success).toBe(false);
  });

  it("rejects path traversal and relative directories", () => {
    expect(
      AuthorizedPathFormSchema.safeParse({
        path: "D:\\Documents\\Notes",
        label: "Notes",
        readOnly: true,
      }).success
    ).toBe(true);
    expect(
      AuthorizedPathFormSchema.safeParse({
        path: "C:\\Users\\..\\Windows",
        label: "Traversal",
        readOnly: true,
      }).success
    ).toBe(false);
    expect(
      AuthorizedPathFormSchema.safeParse({
        path: "relative/folder",
        label: "Relative",
        readOnly: true,
      }).success
    ).toBe(false);
  });

  it("validates settings, memory, and task inputs", () => {
    expect(
      SettingsFormSchema.safeParse({
        autonomyMode: "ASK",
        ollamaEndpoint: "http://127.0.0.1:11434",
        selectedModel: "",
        confirmDestructive: true,
      }).success
    ).toBe(true);

    expect(
      MemoryFormSchema.safeParse({ category: "preference", content: "   " }).success
    ).toBe(false);
    expect(
      TaskFormSchema.safeParse({ title: "Audit logs", description: "Check weekly" }).success
    ).toBe(true);
  });

  it("formats structured IPC errors cleanly", () => {
    const formatted = parseIpcError(
      JSON.stringify({ code: "PERMISSION_DENIED", message: "ASK mode blocks execution." })
    );
    expect(formatted).toBe("[PERMISSION_DENIED] ASK mode blocks execution.");
  });
});
