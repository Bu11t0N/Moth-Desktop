import { test, expect, type Page } from "@playwright/test";

async function open(page: Page, lang = "ru", connected = false) {
  await page.addInitScript(
    ({ lang, connected }) => {
      const w = window as unknown as {
        isTauri: boolean;
        __TAURI_INTERNALS__: unknown;
        requests: string[];
        stall: boolean;
      };
      w.isTauri = true;
      w.requests = [];
      localStorage.setItem("moth.experience.v1", JSON.stringify({ detailedIcons: true }));
      const profiles = ["Local", "Stockholm", "Helsinki", "Old"].map(
        (name, i) => ({
          id: String(i),
          name,
          host: `s${i}.invalid`,
          port: 443,
          protocol: "VLESS",
          security: "Reality",
          transport: "TCP",
        }),
      );
      type Filter = {
        mode: string;
        hideUnavailable: boolean;
        keywords: { text: string; enabled: boolean }[];
      };
      const state = {
        profiles,
        favorites: ["1"],
        archived: ["3"],
        selected: "0",
        version: "0.4.0",
        engines: [],
        settings: { language: lang, theme: "light" },
        serverFilter: {
          mode: "exclude",
          keywords: [],
          hideUnavailable: false,
        } as Filter,
        filteredOut: [] as string[],
        subscriptions: [
          {
            id: "north",
            name: "North",
            profiles: ["1", "2"],
            sendHwid: false,
            sendDeviceInfo: false,
            userAgent: "Moth/0.4.0",
            refreshHours: 0,
            vpnOnly: false,
            allowHttp: false,
            lastAttempt: null,
            lastSuccess: null,
            lastError: null,
            quota: { usedBytes: null, totalBytes: null, expires: null },
          },
        ],
        capabilities: {
          platform: "windows",
          secureStorage: true,
          systemTunnel: true,
          killSwitch: false,
        },
      };
      let failed = false;
      w.__TAURI_INTERNALS__ = {
        invoke: async (
          cmd: string,
          args: { input?: Filter; id: string; automatic?: boolean },
        ) => {
          if (cmd === "update_monitor_mode") return false;
          if (cmd === "tunnel_status")
            return {
              phase: connected ? "connected" : "disconnected",
              ownedByCaller: connected,
              error: null,
            };
          if (cmd === "save_server_filter") {
            state.serverFilter = args.input!;
            const { mode, keywords } = state.serverFilter;
            const active = keywords.filter((k) => k.enabled);
            state.filteredOut = profiles
              .filter(
                (p) =>
                  active.length &&
                  active.some((k) =>
                    p.name.toLowerCase().includes(k.text.toLowerCase()),
                  ) !==
                    (mode === "only"),
              )
              .map((p) => p.id);
          }
          if (cmd === "probe_server") {
            w.requests.push(cmd + args.id);
            const delayed = w.stall;
            while (w.stall)
              await new Promise((resolve) => setTimeout(resolve, 10));
            if (args.id === "1" && !failed) {
              failed = true;
              throw { code: "probeTls" };
            }
            if (args.id === "3") throw { code: "engineUnavailable" };
            return {
              profileId: args.id,
              latencyMs: delayed ? 999 : [70, 12, 25][Number(args.id)],
            };
          }
          if (cmd === "select_server") {
            w.requests.push(cmd + args.id + String(args.automatic));
            state.selected = args.id;
          }
          if (cmd === "disconnect_vpn" || cmd === "connect_vpn")
            w.requests.push(cmd);
          return structuredClone(state);
        },
      };
    },
    { lang, connected },
  );
  await page.goto("/");
  await page.locator('[data-page="servers"]').first().click();
}
const requests = (page: Page) =>
  page.evaluate(() => (window as unknown as { requests: string[] }).requests);

test("groups keep favorite ownership, search scope, keyboard filter and disabled terms", async ({
  page,
}) => {
  await open(page);
  await expect(page.locator("[data-visible-count]")).toHaveText(
    "Показано 4 / 4",
  );
  await expect(page.locator('[data-server-id="1"] p')).toContainText("North");
  await expect(page.locator(".server-group h2").first()).toContainText(
    "Мои серверы",
  );
  await page.locator("#server-scope").selectOption("north");
  await page.locator("#favorites-only").check();
  await expect(page.locator(".server-row h3")).toHaveText("Stockholm");
  await page.locator("#favorites-only").uncheck();
  await page.locator("[data-edit-filter]").click();
  const dialog = page.locator("#server-filter");
  await dialog.locator("form input").fill("  STOCK  ");
  await dialog.locator("form input").press("Enter");
  await dialog.locator("form input").fill("stock");
  await dialog.locator("form input").press("Enter");
  await expect(dialog.locator("[data-enable-term]")).toHaveCount(1);
  await dialog.locator("[data-save-filter]").click();
  await expect(page.locator(".server-row h3")).toHaveText("Helsinki");
  await page.locator("[data-edit-filter]").click();
  await dialog.locator("select").selectOption("only");
  await dialog.locator("[data-save-filter]").click();
  await expect(page.locator(".server-row h3")).toHaveText("Stockholm");
  await page.locator("[data-edit-filter]").click();
  await dialog.locator("[data-enable-term]").uncheck();
  await dialog.locator("[data-save-filter]").click();
  await expect(page.locator(".server-row h3")).toHaveCount(2);
  await page.locator("[data-edit-filter]").click();
  await expect(dialog.locator("[data-enable-term]")).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(dialog).not.toBeVisible();
});

test("group checks include hidden failures but never disconnect the VPN", async ({
  page,
}) => {
  await open(page, "en", true);
  await expect(page.locator("[data-probe-auto]")).toBeDisabled();
  await page.locator('[data-probe-group="north"]').click();
  await page.locator('[data-server-id="1"] .probe-result summary').click();
  await expect(page.locator('[data-server-id="1"] .probe-result span')).toHaveText("TLS error");
  await page.locator('[data-probe="3"]').click();
  await page.locator('[data-server-id="3"] .probe-result summary').click();
  await expect(page.locator('[data-server-id="3"] .probe-result span')).toHaveText("Engine unavailable");
  await page.locator("#hide-unavailable").check();
  await expect(page.locator(".server-row")).toHaveCount(3);
  await page.locator('[data-probe-group="north"]').click();
  await expect(page.locator('[data-server-id="1"] .probe-result')).toHaveText(
    "HTTPS · 12 ms",
  );
  expect(await requests(page)).toEqual([
    "probe_server1",
    "probe_server2",
    "probe_server3",
    "probe_server1",
    "probe_server2",
  ]);
});

test("cancel discards in-flight sample and keeps old latency, fresh auto-pick ignores archive", async ({
  page,
}) => {
  await open(page);
  await page.locator('[data-probe="0"]').click();
  const result = page.locator('[data-server-id="0"] .probe-result');
  await expect(result).toHaveText("HTTPS · 70 мс");
  await page.evaluate(() => {
    (window as unknown as { stall: boolean }).stall = true;
  });
  await page.locator("[data-probe-all]").click();
  await page.locator("[data-probe-cancel]").click();
  await page.evaluate(() => {
    (window as unknown as { stall: boolean }).stall = false;
  });
  await expect(page.locator("[data-check-notice]")).toContainText("отменена");
  await expect(result).toHaveText("HTTPS · 70 мс");
  expect(await requests(page)).toEqual(["probe_server0", "probe_server0"]);
  await page.locator("[data-probe-auto]").click();
  await expect(page.locator(".server-row.chosen h3")).toHaveText("Helsinki");
  expect((await requests(page)).slice(2)).toEqual([
    "probe_server0",
    "probe_server1",
    "probe_server2",
    "select_server2true",
  ]);
  await page.locator("#server-sort").selectOption("latency");
  await expect(
    page
      .locator('[data-probe-group="north"]')
      .locator("xpath=../..")
      .locator("h3")
      .first(),
  ).toHaveText("Helsinki");
});

test("manual choice takes precedence over an outstanding automatic check", async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    (window as unknown as { stall: boolean }).stall = true;
  });
  await page.locator("[data-probe-auto]").click();
  await page.locator('[data-select="1"]').click();
  await expect(page.locator(".server-row.chosen h3")).toHaveText("Stockholm");
  await page.evaluate(() => {
    (window as unknown as { stall: boolean }).stall = false;
  });
  await expect(page.locator("[data-probe-cancel]")).toHaveCount(0);
  await expect(page.locator(".server-row.chosen h3")).toHaveText("Stockholm");
  expect(await requests(page)).toEqual([
    "probe_server0",
    "select_server1undefined",
  ]);
});

test("server controls fit the minimum desktop window and remain keyboard accessible", async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await open(page, "en");
  const search = page.locator("#server-search");
  await page.keyboard.press("Control+f");
  await expect(search).toBeFocused();
  await search.pressSequentially("North");
  await expect(search).toHaveValue("North");
  await expect(search).toBeFocused();
  await expect(page.locator(".server-row")).toHaveCount(2);
  await page.keyboard.press("Tab");
  await expect(page.locator("#server-scope")).toBeFocused();
  await expect(page.locator(".server-group-bar").first()).toBeVisible();
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(800);
  await page.locator("[data-edit-filter]").press("Enter");
  await expect(page.getByRole("textbox", { name: "Keyword" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.locator("[data-edit-filter]")).toBeFocused();
});
