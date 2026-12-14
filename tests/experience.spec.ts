import { expect, test } from "@playwright/test";

test("appearance preferences are effective and survive reload", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto("/");
  await page.locator('[data-page="settings"]').first().click();
  const form = page.locator("[data-experience-form]");
  await form.locator('[name="language"]').selectOption("en");
  await form.locator('[name="theme"]').selectOption("system");
  await form.locator('[name="amoled"]').check();
  await form.locator('[name="largeTitles"]').uncheck();
  await form.locator('[name="serverSort"]').selectOption("name");
  await form.locator('[name="notifyUptime"]').check();
  await form.locator('[name="detailedIcons"]').check();
  await form.getByRole("button", { name: /Сохранить|Save/ }).click();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "amoled");
  await expect(page.locator("html")).toHaveAttribute("data-large-titles", "false");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await page.locator('[data-page="servers"]').first().click();
  await expect(page.locator("#server-sort")).toHaveValue("name");
  await page.locator("#server-sort").selectOption("source");
  await page.reload();
  await page.locator('[data-page="settings"]').first().click();
  await expect(form.locator('[name="serverSort"]')).toHaveValue("source");
  await expect(form.locator('[name="notifyUptime"]')).toBeChecked();
  await expect(form.locator('[name="detailedIcons"]')).toBeChecked();
});

test("system language mode follows the browser locale", async ({ browser }) => {
  for (const [locale, lang] of [["ru-RU", "ru"], ["en-US", "en"]]) {
    const context = await browser.newContext({ locale });
    const page = await context.newPage();
    await page.goto("/");
    await page.locator('[data-page="settings"]').first().click();
    const form = page.locator("[data-experience-form]");
    await form.locator('[name="language"]').selectOption("system");
    await form.getByRole("button", { name: /Сохранить|Save/ }).click();
    await expect(page.locator("html")).toHaveAttribute("lang", lang);
    await context.close();
  }
});
