import { expect, test } from "@playwright/test";
test("developer threshold applies through IPC and crash view omits extra fields", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const w = window as any;
    w.isTauri = true;
    w.capture = [];
    let panic = true;
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args: any) => {
        if (cmd === "tunnel_status")
          return { phase: "disconnected", ownedByCaller: false, error: null };
        if (cmd === "update_monitor_mode") return false;
        if (cmd === "egress_guard_status")
          return { enabled: false, filtering: false, ownedByCaller: false };
        if (cmd === "set_diagnostic_level") {
          w.capture.push(args.level);
          return;
        }
        if (cmd === "clear_crash_record") {
          panic = false;
          return;
        }
        if (cmd === "crash_record")
          return panic
            ? {
                at: 1700000000,
                version: "0.4.3",
                platform: "linux",
                raw: "private-url-token",
              }
            : null;
        if (cmd === "diagnostic_snapshot")
          return { version: "0.4.3", platform: "linux", events: [] };
        return {
          profiles: [],
          selected: null,
          version: "0.4.3",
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
  await expect(page.locator(".build-badge")).toHaveText("0.4.3");
  await page.locator('[data-page="diagnostics"]').click();
  await expect(page.locator("[data-crash-text]")).toContainText(
    "2023-11-14T22:13:20.000Z",
  );
  await expect(page.locator("[data-crash-text]")).not.toContainText(
    "private-url-token",
  );
  await expect(page.locator("[data-developer-edit]")).not.toBeChecked();
  await page.locator("[data-log-capture]").selectOption("VERBOSE");
  await expect
    .poll(() => page.evaluate(() => (window as any).capture))
    .toContain("VERBOSE");
  await page.locator("[data-crash-clear]").click();
  await expect(page.locator("[data-crash-status]")).toHaveText("Записей нет");
  await page.reload();
  await expect(page.locator(".build-badge")).toHaveText("0.4.3");
  await page.locator('[data-page="diagnostics"]').click();
  await expect(page.locator("[data-log-capture]")).toHaveValue("VERBOSE");
});
