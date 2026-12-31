import { expect, test } from "@playwright/test";

test("AURA shell navigation and emergency stop", async ({ page }) => {
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "Home" })).toBeVisible();
  await expect(page.getByText("Core Architecture Modules (11)")).toBeVisible();

  await page.getByRole("button", { name: /Memory/i }).click();
  await expect(page.getByRole("heading", { name: "Memory" })).toBeVisible();

  await page.getByRole("button", { name: /Tools/i }).click();
  await expect(page.getByRole("heading", { name: "Tools" })).toBeVisible();

  await page.getByRole("button", { name: /Settings/i }).click();
  await expect(page.getByText("Authorised Directories")).toBeVisible();

  await page.getByRole("button", { name: /Emergency Stop/i }).click();
  await expect(page.getByText(/Emergency Stop Active:/i)).toBeVisible();
  await page.getByRole("button", { name: /Resume Agent/i }).click();
  await expect(page.getByText(/Emergency Stop Active:/i)).not.toBeVisible();
});
