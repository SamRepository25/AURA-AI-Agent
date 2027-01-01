import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import App from "../App";

describe("AURA desktop shell", () => {
  it("renders dashboard with honest preview status and all 11 modules", () => {
    render(<App />);
    expect(screen.getByText("AURA Status")).toBeInTheDocument();
    expect(screen.getByText("Selected AI Model")).toBeInTheDocument();
    expect(screen.getByText("Autonomy Mode")).toBeInTheDocument();
    expect(screen.getByText("Pending Approvals")).toBeInTheDocument();
    expect(screen.getByText("Core Architecture Modules (11)")).toBeInTheDocument();
    expect(screen.getByText("Permission Engine")).toBeInTheDocument();
    expect(screen.getByText("Model Manager")).toBeInTheDocument();
  });

  it("navigates across sections via sidebar", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: /Settings/i }));
    expect(
      screen.getByText("Agent & Local AI Configuration")
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Chat/i }));
    expect(
      screen.getByText("Local AI Workspace")
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Conversation" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Plan & Act" })).toBeInTheDocument();
  });

  it("toggles Emergency Stop banner", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: /Emergency Stop/i }));
    expect(screen.getByText(/Emergency Stop Active:/i)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Resume Agent/i }));
    expect(screen.queryByText(/Emergency Stop Active:/i)).not.toBeInTheDocument();
  });
});
