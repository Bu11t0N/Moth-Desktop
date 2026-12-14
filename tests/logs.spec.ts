import { expect, test } from "@playwright/test";
import { readFile } from "node:fs/promises";

type Harness = {
  events: Record<string, unknown>[];
  reads: number;
  broken: boolean;
  copied?: string;
};
declare global {
  interface Window {
    logHarness: Harness;
  }
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const secret = "https://private.invalid/list?token=sample-secret";
    const harness = (window.logHarness = {
      reads: 0,
      broken: false,
      events: [
        {
          at: 1700000000,
          code: "probeSucceeded",
          category: "probe",
          level: "info",
          reason: null,
          latencyMs: 42,
          detail: secret,
        },
        {
          at: 1700000001,
          code: "probeError",
          category: "probe",
          level: "error",
          reason: "probeTls",
          url: secret,
        },
        {
          at: 1700000002,
          code: "subscriptionFailed",
          category: "subscription",
          level: "error",
          reason: secret,
        },
        {
          at: 1700000003,
          code: secret,
          category: secret,
          level: secret,
          reason: null,
        },
      ],
    } as Harness);
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (text: string) => {
          harness.copied = text;
        },
      },
    });
    const state = {
      profiles: [],
      selected: null,
      engines: [],
      version: "0.4.0",
      settings: { language: "en", theme: "dark" },
      capabilities: {
        platform: "windows",
        secureStorage: true,
        systemTunnel: true,
        killSwitch: true,
      },
    };
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string) => {
          if (cmd === "update_monitor_mode") return false;
          if (cmd === "tunnel_status")
            return { phase: "disconnected", ownedByCaller: false, error: null };
          if (cmd === "egress_guard_status")
            return { enabled: false, filtering: false, ownedByCaller: false };
          if (cmd === "diagnostic_snapshot" || cmd === "clear_diagnostics") {
            harness.reads++;
            if (harness.broken) throw new Error(secret);
            if (cmd === "clear_diagnostics") harness.events = [];
            return {
              version: state.version,
              platform: "windows",
              events: harness.events,
              secret,
            };
          }
          return state;
        },
      },
    });
  });
  await page.goto("/");
  await page.locator('[data-page="diagnostics"]').click();
});

test("logs filter and preview only typed, visible events for copy and download", async ({
  page,
}) => {
  const rows = page.locator("[data-diagnostic-rows]");
  await expect(rows).toContainText("42 ms");
  await expect(rows).toContainText("probeTls");
  await expect(rows).not.toContainText("sample-secret");
  const open = page.locator("[data-diagnostic-preview]");
  const dialog = page.locator("#diagnostic-preview");
  const text = dialog.locator("pre");
  await open.click();
  await expect(text).not.toContainText("sample-secret");
  await dialog.locator("[data-diagnostic-close]").click();
  await page.locator("[data-diagnostic-level]").selectOption("error");
  await page.locator("[data-diagnostic-category]").selectOption("probe");
  await expect(rows).not.toContainText("42 ms");
  await expect(rows).not.toContainText("Subscription");
  await open.click();
  const body = await text.innerText();
  expect(JSON.parse(body)).toEqual({
    version: "0.4.0",
    platform: "windows",
    events: [
      {
        at: 1700000001,
        code: "probeError",
        level: "error",
        category: "probe",
        reason: "probeTls",
      },
    ],
  });
  await dialog.locator("[data-diagnostic-format]").selectOption("txt");
  await expect(text).toContainText("probeTls");
  const plain = await text.innerText();
  expect(plain).not.toContain("sample-secret");
  await dialog.locator("[data-diagnostic-copy]").click();
  expect(await page.evaluate(() => window.logHarness.copied)).toBe(plain);
  const download = page.waitForEvent("download");
  await dialog.locator("[data-diagnostic-download]").click();
  const file = await download;
  expect(file.suggestedFilename()).toMatch(/\.txt$/);
  expect(await readFile(await file.path(), "utf8")).toBe(plain);
});

test("logs update while visible, hold the preview still and stop polling after navigation", async ({
  page,
}) => {
  const rows = page.locator("[data-diagnostic-rows]");
  await expect(rows).toContainText("probeTls");
  await page.evaluate(() =>
    window.logHarness.events.push({
      at: 1700000004,
      code: "updateReady",
      level: "info",
      category: "update",
      reason: null,
    }),
  );
  await expect(rows).toContainText("Update ready");
  await page.locator("[data-diagnostic-preview]").click();
  const text = page.locator("#diagnostic-preview pre");
  const before = await text.innerText();
  await page.evaluate(() => {
    window.logHarness.events = [];
  });
  await page.waitForTimeout(1700);
  expect(await text.innerText()).toBe(before);
  await page.keyboard.press("Escape");
  await expect(rows).not.toContainText("probeTls");
  await page.locator('[data-page="home"]').click();
  const count = await page.evaluate(() => window.logHarness.reads);
  await page.waitForTimeout(1700);
  expect(await page.evaluate(() => window.logHarness.reads)).toBe(count);
});

test("a failed refresh disables stale export and never prints native error text", async ({
  page,
}) => {
  await expect(page.locator("[data-diagnostic-rows]")).toContainText(
    "probeTls",
  );
  await page.evaluate(() => {
    window.logHarness.broken = true;
  });
  await page.locator("[data-diagnostic-refresh]").click();
  await expect(page.locator("[data-diagnostic-error]")).not.toBeEmpty();
  await expect(page.locator("[data-diagnostic-preview]")).toBeDisabled();
  await expect(page.locator("body")).not.toContainText("sample-secret");
});

test("manual refresh keeps the last 256 events and clearing drops the entire log", async ({
  page,
}) => {
  const rows = page.locator("[data-diagnostic-rows]");
  await expect(rows).toContainText("probeTls");
  await page.locator("[data-diagnostic-live]").uncheck();
  await page.evaluate(() => {
    window.logHarness.events = Array.from({ length: 270 }, (_, latencyMs) => ({
      at: 1700000000 + latencyMs,
      category: "probe",
      level: "info",
      code: "probeSucceeded",
      reason: null,
      latencyMs,
    }));
  });
  await page.locator("[data-diagnostic-refresh]").click();
  await expect(rows.locator("tr")).toHaveCount(256);
  await expect(rows.locator("tr").first()).toContainText("269 ms");
  await expect(rows.locator("tr").last()).toContainText("14 ms");
  await page.locator("[data-diagnostic-level]").selectOption("error");
  await expect(rows).toContainText("No matching events");
  await page.locator("[data-diagnostic-clear]").click();
  await expect(rows).toContainText("No events");
  await expect(page.locator("[data-diagnostic-preview]")).toBeDisabled();
  expect(await page.evaluate(() => window.logHarness.events)).toHaveLength(0);
});
