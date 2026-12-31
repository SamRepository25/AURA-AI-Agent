import type { AppSettings, AutonomyMode } from "../types/domain";
import { SettingsFormSchema } from "../types/validation";
import { ipc } from "./ipc";

export async function saveAppSettings(input: {
  autonomyMode: AutonomyMode;
  ollamaEndpoint: string;
  selectedModel: string;
  confirmDestructive: boolean;
}): Promise<AppSettings> {
  const parsed = SettingsFormSchema.safeParse(input);
  if (!parsed.success) {
    throw new Error(parsed.error.issues[0]?.message ?? "Invalid settings values.");
  }
  return ipc.updateSettings(parsed.data);
}
