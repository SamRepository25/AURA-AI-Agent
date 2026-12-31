import { useEffect } from "react";
import type { NavSection } from "../types/domain";

const NAV_ORDER: NavSection[] = [
  "home",
  "chat",
  "tasks",
  "automations",
  "research",
  "memory",
  "tools",
  "activity",
  "settings",
];

export function useKeyboardShortcuts(options: {
  onNavigate: (section: NavSection) => void;
  onToggleEmergencyStop: () => void;
}) {
  const { onNavigate, onToggleEmergencyStop } = options;

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === "x") {
        event.preventDefault();
        onToggleEmergencyStop();
        return;
      }

      if (event.ctrlKey && !event.shiftKey && !event.altKey) {
        const idx = Number(event.key) - 1;
        if (idx >= 0 && idx < NAV_ORDER.length) {
          const target = NAV_ORDER[idx];
          if (target) {
            event.preventDefault();
            onNavigate(target);
          }
        }
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onNavigate, onToggleEmergencyStop]);
}
