import { test, expect, type Page } from "@playwright/test";

type Variant = "connected" | "other" | "failed" | "disconnected";
async function home(
  page: Page,
  variant: Variant,
  theme = "dark",
  language = "ru",
) {
  page.on("pageerror", (e) => {
    throw e;
  });
  await page.addInitScript(
    ({ variant, theme, language }) => {
      const w = window as Window & {
        isTauri?: boolean;
        __TAURI_INTERNALS__?: unknown;
        requests?: string[];
        noSample?: boolean;
      };
      w.isTauri = true;
      w.requests = [];
      w.__TAURI_INTERNALS__ = {
        transformCallback: () => 1,
        invoke: async (cmd: string) => {
          w.requests!.push(cmd);
          switch (cmd) {
            case "check_updates":
            case "update_status":
              return { phase: "current", update: null, error: null };
            case "update_monitor_mode":
              return false;
            case "egress_guard_status":
              return { enabled: false, filtering: false, ownedByCaller: false };
            case "tunnel_status":
              return {
                phase:
                  variant === "disconnected" ? "disconnected" : "connected",
                ownedByCaller:
                  variant !== "other" && variant !== "disconnected",
                error: variant === "failed" ? "checkFailed" : null,
              };
            case "get_snapshot":
              return {
                selected: "one",
                profiles: [
                  {
                    id: "one",
                    name: "Подключить <img src=x>",
                    host: "ams.example",
                    port: 443,
                    protocol: "VLESS",
                    transport: "TCP",
                    security: "Reality",
                  },
                ],
                subscriptions: [
                  {
                    id: "source",
                    name: "Черновик <img src=x>",
                    profiles: ["one"],
                    quota: {
                      expires: 1893456000,
                      usedBytes: null,
                      totalBytes: null,
                    },
                  },
                ],
                version: "0.4.3",
                engines: [],
                capabilities: {
                  platform: "windows",
                  secureStorage: true,
                  systemTunnel: true,
                  killSwitch: true,
                },
                settings: {
                  theme,
                  language,
                  mtu: 1500,
                  ipv6: true,
                  dns: "https://dns.example/",
                  bootstrapDns: "https://dns.example/",
                  rules: [],
                  splitMode: "bypass",
                  splitApps: [],
                  healthEnabled: false,
                  healthIntervalSeconds: 300,
                  healthUrl: "https://example.com/",
                  autoReconnect: false,
                  failover: false,
                  autoConnect: false,
                },
              };
            case "session_summary":
              if (w.noSample) throw new Error("unavailable");
              return {
                bytesPerSecond: 262144,
                totalBytes: 4194304,
                elapsedSeconds: 3723,
              };
            default:
              return null;
          }
        },
      };
    },
    { variant, theme, language },
  );
  await page.goto("/");
  await expect(page.locator(".selected-name")).toHaveText(
    "Подключить <img src=x>",
  );
}

test("Home shows only current summary counters, never opens history or a flow inspector", async ({
  page,
}) => {
  await home(page, "connected");
  await expect(page.locator("[data-session-live]")).toContainText("1:02:03");
  await expect(page.locator("[data-session-speed]")).toContainText("256");
  await expect(page.locator("[data-session-total]")).toContainText("4");
  await expect(page.locator(".overview img")).toHaveCount(0);
  await expect(page.locator("[data-subscription]")).toContainText(
    "Черновик <img src=x>",
  );
  const requests = await page.evaluate(() => {
    const w = window as Window & { requests: string[]; noSample: boolean };
    w.noSample = true;
    return w.requests;
  });
  expect(requests).toContain("session_summary");
  expect(requests).not.toContain("traffic_snapshot");
  expect(requests).not.toContain("traffic_history");
  await expect(page.locator("[data-session-total]")).toHaveText("—");
});

for (const variant of ["disconnected", "other", "failed"] as const) {
  test(`No counters for ${variant} sessions`, async ({ page }) => {
    await home(page, variant);
    await expect(page.locator("[data-session-live]")).toHaveCount(0);
    await expect(page.locator("[data-session-time]")).toHaveText("—");
    if (variant !== "other")
      await expect(page.locator(".connection-card")).not.toHaveAttribute(
        "data-state",
        "online",
      );
    else await expect(page.locator(".connect")).toBeDisabled();
  });
}

for (const [width, height, theme, language] of [
  [800, 600, "amoled", "ru"],
  [1120, 760, "dark", "ru"],
  [1280, 800, "light", "en"],
] as const) {
  test(`Desktop shell fits ${width}×${height} in ${theme}, ${language}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ reducedMotion: "reduce" });
    await home(page, "connected", theme, language);
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    await expect(page.locator("nav [data-page]")).toHaveCount(7);
    await expect(page.locator(".connect")).toBeInViewport({ ratio: 1 });
    await expect(page.locator(".app-quit")).toBeInViewport({ ratio: 1 });
    await expect(page.locator(".protection-note")).toBeInViewport({ ratio: 1 });
    await expect(page.locator("[data-session-live]")).toBeInViewport({
      ratio: 1,
    });
    const layout = await page.evaluate(() => {
      const pos = (sel: string) =>
        document.querySelector(sel)!.getBoundingClientRect();
      return (
        pos(".sidebar").right <= pos(".connection-card").left &&
        pos(".connection-card").right <= pos(".right-column").left
      );
    });
    expect(layout).toBe(true);
    await page.locator(".right-column .server-choice").click();
    await expect(page.locator("#server-search")).toBeVisible();
    for (const section of [
      "servers",
      "settings",
      "diagnostics",
      "activity",
      "updates",
      "about",
      "home",
    ]) {
      await page.locator(`nav [data-page="${section}"]`).click();
      await expect(
        page.locator(`nav [data-page="${section}"]`),
      ).toHaveAttribute("aria-current", "page");
      await expect(page.locator("h1")).toBeInViewport();
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(width);
      if (section === "settings") {
        await page.locator('[data-settings-target="network"]').click();
        await expect(
          page.locator("#settings-network h2").first(),
        ).toBeInViewport();
      }
    }
  });
}

test("Shortcuts open the matching subscription and focus the server search", async ({
  page,
}) => {
  await home(page, "disconnected");
  await page.locator("[data-subscription]").click();
  await expect(page.locator(".subscription-list details")).toHaveJSProperty(
    "open",
    true,
  );
  await expect(page.locator(".subscription-list summary")).toBeFocused();
  await page.locator('nav [data-page="home"]').click();
  await page.locator(".server-choice").click();
  await expect(page.locator("#server-search")).toBeFocused();
});

test("An empty library offers two distinct working import paths", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const w = window as Window & {
      isTauri?: boolean;
      __TAURI_INTERNALS__?: unknown;
    };
    w.isTauri = true;
    w.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd: string) => {
        if (cmd === "get_snapshot")
          return {
            version: "0.4.3",
            profiles: [],
            subscriptions: [],
            engines: [],
            selected: null,
            capabilities: { platform: "windows", systemTunnel: true },
          };
        if (cmd === "tunnel_status")
          return { phase: "disconnected", ownedByCaller: false, error: null };
        if (cmd === "update_status")
          return { phase: "current", update: null, error: null };
        return null;
      },
    };
  });
  await page.goto("/");
  await expect(page.locator(".connect")).toBeDisabled();
  await page.locator("[data-source-add]").click();
  await expect(page.locator("#source-dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.locator("[data-import]").click();
  await expect(page.locator("#import-dialog")).toBeVisible();
});
