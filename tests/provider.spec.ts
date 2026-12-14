import { test, expect, type Page } from "@playwright/test";

async function setup(page: Page, daysToExpiry = 2) {
  await page.clock.setFixedTime(new Date("2026-12-14T12:00:00.000Z"));
  await page.addInitScript((days) => {
    localStorage.setItem("moth.experience.v1", JSON.stringify({ subscriptionHistory: true }));
    const w = window as unknown as {
      isTauri: boolean;
      __TAURI_INTERNALS__: unknown;
      requests: string[];
    };
    w.isTauri = true;
    w.requests = [];
    const prefs = {
      hasCustomHwid: false,
      hwidEnabled: true,
      deviceEnabled: true,
      userAgent: "",
      expiryWarning: true,
      trafficWarning: 90,
      defaults: { os: "Windows", osVersion: "11", model: "Desktop" },
      device: { os: "", osVersion: "", model: "" },
    };
    const expires = new Date();
    expires.setDate(expires.getDate() + days);
    expires.setHours(23, 59, 59, 0);
    const source = {
      id: "demo",
      name: "Demo",
      profiles: [],
      sendHwid: true,
      sendDeviceInfo: true,
      https: true,
      userAgent: "",
      vpnOnly: true,
      allowHttp: false,
      refreshHours: 0,
      lastSuccess: 1000,
      lastChanged: 900,
      lastError: null,
      skippedLinks: 2,
      hasProvider: true,
      quota: {
        usedBytes: 83,
        totalBytes: 100,
        expires: Math.floor(expires.getTime() / 1000),
      },
    };
    const state = {
      version: "0.4.0",
      subscriptions: [source],
      providerPreferences: prefs,
      profiles: [],
      favorites: [],
      selected: null,
      engines: [],
      settings: {
        language: "en",
        theme: "light",
        mtu: 1500,
        ipv6: true,
        tunStack: "gvisor",
        dns: "https://1.1.1.1/dns-query",
        bootstrapDns: "https://1.1.1.1/dns-query",
        rules: [],
        splitApps: [],
        splitMode: "bypass",
        healthEnabled: false,
        healthIntervalSeconds: 300,
        healthUrl: "https://example.invalid/health",
        autoReconnect: false,
        failover: false,
        autoConnect: false,
      },
      capabilities: {
        platform: "windows",
        systemTunnel: true,
        secureStorage: true,
        killSwitch: true,
      },
    };
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: any) => {
        if (cmd === "update_monitor_mode") return false;
        if (cmd === "tunnel_status")
          return { phase: "disconnected", ownedByCaller: false, error: null };
        if (cmd === "get_device_id" || cmd === "copy_device_id") {
          w.requests.push(cmd);
          return "synthetic-hwid";
        }
        if (cmd === "save_provider_preferences") {
          const { customHwid, ...allowed } = args.input;
          if (customHwid !== "synthetic-hwid") throw Error("missing HWID");
          Object.assign(prefs, allowed, { hasCustomHwid: true });
        }
        if (cmd === "provider_details")
          return {
            announcement: "<img src=x> test",
            links: [["news", "https://example.invalid"]],
            logo: false,
            responseNames: { headers: ["announce"], fields: ["support-url"], raw: "synthetic-private-value" },
            history: [
              {
                at: 900,
                added: ["New"],
                changed: ["Updated"],
                removed: ["Old"],
                metadata: false,
              },
            ],
          };
        if (cmd === "copy_provider_link") w.requests.push(args.kind);
        return state;
      },
    };
  }, daysToExpiry);
  await page.goto("/");
  await expect(page.locator("aside.provider-notice")).toContainText(
    daysToExpiry === 0 ? "Subscription expires today" : "Subscription expires soon",
  );
}

test("subscription defaults, opt-ins and the masked preview agree", async ({
  page,
}) => {
  await setup(page);
  await page.locator('[data-page="settings"]').first().click();
  await page.locator("[data-hwid]").click();
  const settings = page.locator("#hwid-dialog");
  await settings.locator("[data-hwid-copy]").click();
  await expect(settings.locator("#device-id")).toHaveValue("");
  await expect(settings.locator("#hwid-message")).toContainText("copied");
  await settings.getByText("Edit HWID and device details", { exact: true }).click();
  await settings.locator("[name=customHwid]").fill("synthetic-hwid");
  await settings.locator("[name=model]").fill("Notebook");
  await settings.locator("[name=trafficWarning]").selectOption("80");
  await settings.locator("[name=agentPreset]").selectOption("hiddify");
  await settings.locator(".provider-preview summary").click();
  await expect(settings.locator("pre")).toContainText(
    "HiddifyNext/4.1.1 (android) like ClashMeta v2ray sing-box",
  );
  await expect(settings.locator("pre")).not.toContainText("synthetic-hwid");
  await settings.locator("[type=submit]").click();
  await expect(settings).not.toBeVisible();
  await page.locator('[data-page="servers"]').first().click();
  await expect(page.locator(".provider-stats")).toContainText("17 B");
  await expect(page.getByText("Unsupported or invalid links skipped: 2")).toBeVisible();
  await expect(page.locator(".provider-notice").first()).toContainText(
    "83% of traffic used",
  );
  await page.locator("[data-source-edit]").click();
  const form = page.locator("#source-form");
  await form.locator("summary").click();
  await expect(form.locator("pre")).toContainText("x-device-model: Notebook");
  await expect(form.locator("pre")).toContainText("HiddifyNext/4.1.1");
  await form.locator("[name=agentPreset]").selectOption("incy");
  await expect(form.locator("pre")).toContainText(
    "User-Agent: INCY/3.7.9/android",
  );
  await form.locator("[name=url]").fill("https://changed.invalid");
  await expect(form.locator("[name=sendHwid]")).toBeDisabled();
  await expect(form.locator("pre")).not.toContainText("x-hwid");
  expect(await page.evaluate(() => (window as any).requests)).toEqual([
    "copy_device_id",
  ]);
});

test("a subscription ending on the local calendar date has a distinct warning", async ({ page }) => {
  await setup(page, 0);
});

test("announcements and history render as text; links only copy on explicit request", async ({
  page,
}) => {
  await setup(page);
  await page.locator('[data-page="servers"]').first().click();
  await page.locator("[data-provider]").click();
  const dialog = page.locator("#provider-details");
  await expect(dialog.locator(".announcement")).toContainText(
    "<img src=x> test",
  );
  await expect(dialog.locator("img")).toHaveCount(0);
  const history=dialog.locator("[data-subscription-change]");
  await history.locator("summary").click();
  await expect(history.locator("li")).toHaveText(["New", "Updated", "Old"]);
  const names=dialog.locator("[data-response-names]");
  await names.locator("summary").click();
  await expect(names.locator("code")).toHaveText(["announce", "support-url"]);
  await expect(names).not.toContainText("synthetic-private-value");
  await dialog.locator("[data-link]").click();
  await expect(dialog.locator("[role=status]")).toContainText("Link copied");
  expect(await page.evaluate(() => (window as any).requests)).toEqual(["news"]);
});
