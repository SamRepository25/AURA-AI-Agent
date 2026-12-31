import type { OllamaStatus } from "../types/domain";
import { LocalEndpointSchema } from "../types/validation";
import { ipc, isTauriRuntime } from "./ipc";

export async function probeLocalOllama(endpoint?: string): Promise<OllamaStatus> {
  if (endpoint) {
    const check = LocalEndpointSchema.safeParse(endpoint);
    if (!check.success) {
      return {
        endpoint,
        reachable: false,
        version: null,
        models: [],
        error: check.error.issues[0]?.message ?? "Invalid local Ollama endpoint.",
        checkedAt: new Date().toISOString(),
      };
    }
  }

  if (!isTauriRuntime()) {
    return {
      endpoint: endpoint ?? "http://127.0.0.1:11434",
      reachable: false,
      version: null,
      models: [],
      error:
        "Browser preview mode cannot query the Rust Ollama service. Start AURA as a Tauri desktop app to check local Ollama availability.",
      checkedAt: new Date().toISOString(),
    };
  }

  return ipc.checkOllamaStatus(endpoint);
}
