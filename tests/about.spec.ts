import { expect, test } from "@playwright/test";
test("GitHub changelog refresh is on demand, literal, and redisplays offline", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const w = window as any;
    w.isTauri = true;
    w.calls = 0;
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "tunnel_status")
          return { phase: "disconnected", ownedByCaller: false, error: null };
        if (cmd === "update_monitor_mode") return false;
        if (cmd === "bundled_changelog") return "Bundled 0.4.1 notes";
        if (cmd === "release_history") {
          w.calls++;
          if (w.calls > 1) throw new Error();
          return [{ version: "0.4.1", body: "<img src=x onerror=alert(1)>" }];
        }
        return {
          profiles: [],
          selected: null,
          version: "0.4.1",
          engines: [],
          capabilities: {
            platform: "linux",
            secureStorage: true,
            systemTunnel: true,
            killSwitch: true,
          },
        };
      },
    };
  });
  await page.goto("/");
  await page.locator('[data-page="about"]').click();
  expect(await page.evaluate(() => (window as any).calls)).toBe(0);
  await page.locator("[data-release-refresh]").click();
  await page.locator("[data-release-notes] summary").click();
  await expect(page.locator("[data-release-notes] pre")).toHaveText(
    "<img src=x onerror=alert(1)>",
  );
  await expect(page.locator("[data-release-notes] img")).toHaveCount(0);
  await page.locator("[data-release-refresh]").click();
  await expect(page.locator("[data-release-status]")).toContainText(
    "сохранённая копия",
  );
  await page.reload();
  await page.locator('[data-page="about"]').click();
  await expect(page.locator("[data-release-status]")).toContainText(
    "Сохранённая копия",
  );
  await expect(page.locator("[data-release-notes] summary")).toContainText(
    "0.4.1",
  );
});
