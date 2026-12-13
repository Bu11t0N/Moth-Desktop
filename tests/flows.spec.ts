import { test, expect } from "@playwright/test";

test("close only confirmed, observed flows and clear recent rows across sessions", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const w = window as any;
    w.isTauri = true;
    w.closes = [];
    w.phase = 0;
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args: any) => {
        if (cmd === "tunnel_status")
          return { phase: "connected", ownedByCaller: true, error: null };
        if (cmd === "egress_guard_status")
          return { enabled: false, filtering: false, ownedByCaller: false };
        if (cmd === "update_monitor_mode") return false;
        if (cmd === "traffic_snapshot") {
          const c = {
            network: "tcp",
            host: "example.org",
            process: "<app>",
            destinationIp: "192.0.2.2",
            port: 443,
            rule: "Domain",
            started: "2026-03-01T10:12:34Z",
            uploadedBytes: 512,
            downloadedBytes: 1024,
            via: "proxy",
          };
          const rows =
            w.phase === 0
              ? [
                  { ...c, token: "one" },
                  { ...c, token: "two" },
                ]
              : [];
          return {
            session: w.phase === 3 ? "fresh" : "initial",
            elapsedSeconds: 30,
            uploadedBytes: 1024,
            downloadedBytes: 2048,
            uploadPerSecond: null,
            downloadPerSecond: null,
            connectionsTotal: w.phase === 1 ? 150 : rows.length,
            connections: rows,
          };
        }
        if (cmd === "close_flows") {
          w.closes.push(args);
          return args.tokens.length;
        }
        if (cmd === "traffic_history") return { enabled: false, entries: [] };
        return {
          profiles: [],
          selected: null,
          version: "0.4.0",
          engines: [],
          capabilities: {
            platform: "windows",
            secureStorage: true,
            systemTunnel: true,
            killSwitch: true,
          },
        };
      },
    };
  });
  await page.goto("/");
  await page.locator('[data-page="activity"]').click();
  const view = page.locator("[data-traffic-view]");
  await expect(view.locator(".flow-group")).toHaveCount(1, { timeout: 3500 });
  await expect(view.locator(".flow-group")).toContainText("<app>");
  await expect(view.locator(".flow-group app")).toHaveCount(0);
  await expect(view).toContainText("Domain");
  await expect(view).toContainText("192.0.2.2");
  page.once("dialog", (d) => d.dismiss());
  await view.locator('[data-close-flow="one"]').click();
  expect(await page.evaluate(() => (window as any).closes)).toHaveLength(0);
  page.once("dialog", (d) => d.accept());
  await view.locator('[data-close-flow="one,two"]').click();
  await expect
    .poll(() => page.evaluate(() => (window as any).closes))
    .toEqual([{ session: "initial", tokens: ["one", "two"] }]);
  await page.evaluate(() => {
    (window as any).phase = 1;
  });
  await expect(view).toContainText("150");
  await expect(view.locator("[data-recent-flows]")).toHaveCount(0);
  await page.evaluate(() => {
    (window as any).phase = 0;
  });
  await expect(view.locator(".flow-group")).toHaveCount(1);
  await page.evaluate(() => {
    (window as any).phase = 2;
  });
  await expect(view.locator("[data-recent-flows] tbody tr")).toHaveCount(2);
  await expect(view.locator("[data-recent-flows] button")).toHaveCount(0);
  await page.evaluate(() => {
    (window as any).phase = 3;
  });
  await expect(view.locator("[data-recent-flows]")).toHaveCount(0);
});
