import { test, expect, type Page } from "@playwright/test";

const failed = { phase: "disconnected", ownedByCaller: false, error: null };
async function setup(page: Page) {
  await page.addInitScript((failure) => {
    const w = window as unknown as {
      isTauri: boolean; __TAURI_INTERNALS__: unknown;
      settings: Record<string, unknown>; calls: string[];
      activeChecks: number; peakChecks: number; connectedServer?: string;
    };
    w.isTauri = true;
    w.calls = [];
    w.settings = {
      mtu: 1500, ipv6: true, dns: "https://1.1.1.1/dns-query",
      bootstrapDns: "https://1.1.1.1/dns-query", splitMode: "bypass", splitApps: [],
      healthEnabled: true, healthIntervalSeconds: 300, healthUrl: "https://cp.cloudflare.com/generate_204",
      rules: [], language: "en", theme: "system",
    };
    w.activeChecks = 0;
    w.peakChecks = 0;
    let selected = "0";
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: { input: Record<string, unknown>; id: string }) => {
        w.calls.push(cmd);
        if (cmd === "save_connection_settings") w.settings = args!.input;
        if (cmd === "preview_routing_rules") return {
          rules: [
            { id:"example-1",kind:"suffix",name:"One",value:"test.invalid",enabled:true,target:"proxy" },
            { id:"example-2",kind:"domain",name:"Two",value:"other.invalid",enabled:false,target:"block" },
          ],
          invalid:1,duplicates:1,overLimit:0,
        };
        if (cmd === "select_server") selected = args!.id;
        if (cmd === "tunnel_status") return failure;
        if (cmd === "connect_vpn") {
          w.connectedServer = args!.id;
          return { phase: "connected", ownedByCaller: true, error: null };
        }
        if (cmd === "service_status") return { version: "0.4.3", protocol: 2, systemTunnel: true, engines: [] };
        if (cmd === "probe_server") {
          w.peakChecks = Math.max(w.peakChecks, ++w.activeChecks);
          await new Promise((resolve) => setTimeout(resolve, 120));
          --w.activeChecks;
          return { profileId: args!.id, latencyMs: Number(args!.id) * 5 + 2, mode: w.settings.probeMode || "full" };
        }
        return {
          profiles: ["0", "1", "2"].map((id) => ({
            id, name: "Synthetic " + id, host: "s" + id + ".invalid",
            port: 443, protocol: "VLESS", security: "TLS", transport: "TCP",
          })),
          selected, engines: [], version: "0.4.3", settings: w.settings,
          capabilities: { platform: "windows", secureStorage: true, systemTunnel: true, killSwitch: false },
        };
      },
    };
  }, failed);
  await page.goto("/");
  await page.locator('[data-page="settings"]').first().click();
}

test("routing import is reviewed and reordered as a draft before saving", async ({ page }) => {
  await setup(page);
  await page.locator("[data-paste-rules]").click();
  await page.locator("[data-rules-text]").fill("suffix:test.invalid\ndomain:other.invalid block\ninvalid");
  await page.locator("[data-rules-preview]").click();
  await expect(page.locator("[data-rules-summary]")).toHaveText("Add: 2. Invalid: 1. Duplicates: 1. Over limit: 0.");
  await page.locator("[data-rules-apply]").click();
  await expect(page.locator("[data-rule]")).toHaveCount(2);
  await expect(page.locator('[data-rule="example-2"] [data-rule-enabled]')).not.toBeChecked();
  const savedRules = () => page.evaluate(() => (window as unknown as {settings: {rules: unknown[]}}).settings.rules);
  expect(await savedRules()).toEqual([]);
  await page.locator('[data-rule-down="example-1"]').click();
  await expect(page.locator("[data-rule-name]").first()).toHaveValue("Two");
  await page.locator("#network-settings button:not([type])").last().click();
  await expect.poll(savedRules).toMatchObject([
    {name:"Two",enabled:false,target:"block"},
    {name:"One",enabled:true,target:"proxy"},
  ]);
});

test("opt-in connect uses measured HTTPS winner, not a TCP or unmeasured peer", async ({ page }) => {
  await setup(page);
  await page.locator('[name="autoSelectOnConnect"]').check();
  await page.locator('#network-settings button:not([type])').last().click();
  await expect.poll(() => page.evaluate(() => (window as unknown as {settings: {autoSelectOnConnect?: boolean}}).settings.autoSelectOnConnect)).toBe(true);
  await page.locator('[data-page="servers"]').first().click();
  await page.locator('[data-select="2"]').click();
  await expect(page.locator('.server-row.chosen h3')).toHaveText("Synthetic 2");
  await page.locator('[data-probe-all]').click();
  await expect(page.locator('[data-probe-cancel]')).toHaveCount(0);
  await expect(page.locator('[data-server-id="0"] .probe-result')).toHaveText("HTTPS · 2 ms");
  await page.locator('[data-page="home"]').first().click();
  await page.locator(".connect").click();
  await expect.poll(() => page.evaluate(() => (window as unknown as {connectedServer?: string}).connectedServer)).toBe("0");
});

test("persistent probe controls distinguish TCP and HTTPS and use bounded parallelism", async ({ page }) => {
  await setup(page);
  await page.locator('[name="probeMode"]').selectOption("tcp");
  await page.locator('[name="probeParallel"]').fill("2");
  await page.locator('[name="healthTimeoutMs"]').fill("1000");
  await page.locator('[name="probeTimeoutMs"]').fill("550");
  await page.locator('[data-probe-preset]').selectOption({ label: "Google" });
  await page.locator("#network-settings button:not([type])").last().click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { settings: unknown }).settings))
    .toMatchObject({ probeMode:"tcp", probeParallel:2, probeTimeoutMs:550, healthTimeoutMs:1000, probeUrl:"https://www.gstatic.com/generate_204" });
  await page.locator('[data-page="servers"]').first().click();
  await expect(page.locator("[data-probe-auto]")).toBeDisabled();
  await page.locator("[data-probe-all]").click();
  await expect(page.locator('[data-server-id="1"] .probe-result')).toHaveText("TCP · 7 ms");
  await expect(page.locator("[data-probe-cancel]")).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { peakChecks: number }).peakChecks)).toBe(2);

  await page.locator('[data-page="settings"]').first().click();
  await page.locator('[name="probeMode"]').selectOption("full");
  await page.locator("#network-settings button:not([type])").last().click();
  await page.locator('[data-page="servers"]').first().click();
  await expect(page.locator('[data-server-id="1"] .probe-result')).toHaveText("");
  await page.locator("[data-probe-auto]").click();
  await expect(page.locator("[data-probe-cancel]")).toHaveCount(0);
  const launches = () => page.evaluate(() => (window as unknown as { calls: string[] }).calls.filter(c => c === "probe_server").length);
  await expect.poll(launches).toBe(6);
  await page.locator("[data-probe-auto]").click();
  await expect(page.locator("[data-probe-cancel]")).toHaveCount(0);
  expect(await launches()).toBe(6);
});
