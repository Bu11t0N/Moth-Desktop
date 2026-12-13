import { test, expect, type Page } from "@playwright/test";

// Browser tests substitute only the Tauri boundary. The parser, destination
// and one-use token checks also run in the Rust suites.
const wrapper =
  "moth://import-sub?url=https%3A%2F%2Fprovider.invalid%3A8443%2Fsynthetic-secret%3Fx%3D1&name=Provider";
const server = "happ://add/trojan://synthetic-secret@a.invalid:443";
type Actions = { actions: unknown[]; resolvePreview?: () => void };
async function setup(page: Page, language: "ru" | "en" = "ru") {
  await page.addInitScript(
    ({ language, wrapper, server }) => {
      const w = window as unknown as Actions & {
        isTauri: boolean;
        __TAURI_INTERNALS__: unknown;
      };
      w.isTauri = true;
      w.actions = [];
      const profile = {
        id: "a",
        name: "Demo",
        host: "a.invalid",
        port: 443,
        protocol: "Trojan",
        transport: "TCP",
        security: "TLS",
      };
      const source = {
        id: "new",
        name: "Provider",
        profiles: [] as string[],
        refreshHours: 0,
        lastSuccess: null,
        quota: { usedBytes: null, totalBytes: null, expires: null },
      };
      const state = {
        profiles: [] as (typeof profile)[],
        subscriptions: [] as (typeof source)[],
        selected: null,
        version: "0.4.0",
        engines: [],
        settings: { language, theme: "light" },
        capabilities: {
          platform: "windows",
          systemTunnel: true,
          secureStorage: true,
          killSwitch: true,
        },
      };
      let count = 0;
      w.__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args?: any) => {
          if (cmd === "update_monitor_mode") return false;
          if (cmd === "tunnel_status")
            return { phase: "disconnected", ownedByCaller: false, error: null };
          if (cmd === "preview_client_link") {
            w.actions.push("preview");
            if (args.text === "happ://add/wait")
              await new Promise<void>((resolve) => {
                w.resolvePreview = resolve;
              });
            else if (![wrapper, server].includes(args.text))
              throw "Некорректная или неподдерживаемая ссылка импорта";
            return {
              token: "token-" + ++count,
              summary:
                args.text === server
                  ? {
                      kind: "servers",
                      endpoints: ["Trojan · a.invalid:443", "<img src=x>"],
                    }
                  : {
                      kind: "subscription",
                      origin: "https://provider.invalid:8443",
                      name: "Provider",
                    },
            };
          }
          if (cmd === "discard_client_link")
            w.actions.push(["discard", args.token]);
          if (cmd === "confirm_client_link") {
            w.actions.push(["confirm", args.token, args.input]);
            if (args.input) {
              source.name = args.input.name;
              state.subscriptions = [source];
            } else state.profiles = [profile];
            return { snapshot: state, subscription: args.input ? "new" : null };
          }
          if (cmd === "refresh_subscription") {
            w.actions.push(["refresh", args.id]);
            source.profiles = [profile.id];
            state.profiles = [profile];
          }
          if (
            [
              "import_servers",
              "save_subscription",
              "preview_clash",
              "connect_vpn",
            ].includes(cmd)
          )
            w.actions.push(cmd);
          return state;
        },
      };
    },
    { language, wrapper, server },
  );
  await page.goto("/");
  await expect(page.locator(".build-badge")).toHaveText("0.4.0");
}
const actions = (page: Page) =>
  page.evaluate(() => (window as unknown as Actions).actions);
async function paste(page: Page, text: string) {
  await page.locator("button[data-import]").first().click();
  await page.locator("#server-links").fill(text);
  await page.locator("#import-form button[type=submit]").click();
}

test("Home: only the confirmed source is saved and refreshed, never on preview or Escape", async ({
  page,
}) => {
  await setup(page);
  await paste(page, wrapper);
  const review = page.locator("#source-dialog");
  await expect(review.locator("[data-review] strong")).toHaveText(
    "https://provider.invalid:8443",
  );
  await expect(page.locator("#server-links")).toHaveValue("");
  await expect(review.locator("[name=url]")).toHaveValue("");
  await expect(review.locator("[name=url]")).toBeHidden();
  await expect(review.locator("[name=name]")).toHaveValue("Provider");
  await expect(review.locator("[name=sendHwid]")).not.toBeChecked();
  await expect(review.locator("[name=sendDeviceInfo]")).toBeDisabled();
  await expect(review.locator("[name=allowHttp]")).toBeHidden();
  await expect(page.locator("body")).not.toContainText("synthetic-secret");
  expect(await actions(page)).toEqual(["preview"]);
  await page.keyboard.press("Escape");
  await expect
    .poll(() => actions(page))
    .toEqual(["preview", ["discard", "token-1"]]);
  await expect(review).not.toBeVisible();
  await paste(page, wrapper);
  await review.locator("[name=name]").fill("Reviewed");
  await review.locator("[name=vpnOnly]").check();
  await review.getByRole("button", { name: "Сохранить и обновить" }).click();
  await expect(page.locator(".subscription-list h2")).toHaveText("Reviewed");
  await expect(page.locator(".server-row h3")).toHaveText("Demo");
  expect(await actions(page)).toEqual([
    "preview",
    ["discard", "token-1"],
    "preview",
    [
      "confirm",
      "token-2",
      {
        name: "Reviewed",
        id: null,
        url: "",
        allowHttp: false,
        sendHwid: false,
        sendDeviceInfo: false,
        refreshHours: 0,
        userAgent: "", // Inherit the global User-Agent, Moth/current version by default.
        vpnOnly: true,
      },
    ],
    ["refresh", "new"],
  ]);
});

test("Add subscription: a wrapped link never inherits pre-review device consent", async ({
  page,
}) => {
  await setup(page, "en");
  await page.locator('[data-page="servers"]').first().click();
  await page
    .getByRole("button", { name: "Add subscription", exact: true })
    .click();
  const dialog = page.locator("#source-dialog");
  await dialog.locator("[name=sendHwid]").check();
  await dialog.locator("[name=sendDeviceInfo]").check();
  await dialog.locator("[name=allowHttp]").check();
  await dialog.locator("[name=url]").fill(wrapper);
  await dialog.getByRole("button", { name: "Preview", exact: true }).click();
  await expect(dialog.locator("[data-review] strong")).toHaveText(
    "https://provider.invalid:8443",
  );
  for (const key of ["sendHwid", "sendDeviceInfo", "allowHttp"])
    await expect(dialog.locator("[name=" + key + "]")).not.toBeChecked();
  await dialog.locator("[name=sendHwid]").check();
  await dialog.locator("[name=sendDeviceInfo]").check();
  expect(await actions(page)).toEqual(["preview"]);
  await dialog.getByRole("button", { name: "Save and refresh" }).click();
  await expect(page.locator(".server-row h3")).toHaveText("Demo");
  expect(await actions(page)).toEqual([
    "preview",
    [
      "confirm",
      "token-1",
      expect.objectContaining({
        url: "",
        name: "Provider",
        sendHwid: true,
        sendDeviceInfo: true,
        allowHttp: false,
      }),
    ],
    ["refresh", "new"],
  ]);
});

test("Wrapped servers display endpoints as text and require explicit local import", async ({
  page,
}) => {
  await setup(page);
  await paste(page, server);
  const dialog = page.getByRole("dialog", {
    name: "Подтвердите импорт серверов",
  });
  await expect(dialog.getByText("Trojan · a.invalid:443")).toBeVisible();
  await expect(dialog.locator("img")).toHaveCount(0);
  await expect(page.locator("#server-links")).toHaveValue("");
  await dialog.getByRole("button", { name: "Отмена" }).click();
  await expect
    .poll(() => actions(page))
    .toEqual(["preview", ["discard", "token-1"]]);
  await paste(page, server);
  await dialog.getByRole("button", { name: "Добавить серверы" }).click();
  await expect(page.locator(".server-row h3")).toHaveText("Demo");
  expect(await actions(page)).toEqual([
    "preview",
    ["discard", "token-1"],
    "preview",
    ["confirm", "token-2", null],
  ]);
});

test("Invalid and late previews do not fall through to ordinary import or reopen a cancelled dialog", async ({
  page,
}) => {
  await setup(page);
  await paste(page, "happ://add/bad");
  await expect(page.locator("#import-error")).toHaveText(
    "Некорректная или неподдерживаемая ссылка импорта",
  );
  await page.locator("#server-links").fill("happ://add/wait");
  await page.locator("#import-form button[type=submit]").click();
  await expect.poll(() => actions(page)).toEqual(["preview", "preview"]);
  await page.keyboard.press("Escape");
  await expect(page.locator("#import-dialog")).not.toBeVisible();
  await page.evaluate(() => (window as unknown as Actions).resolvePreview!());
  await expect
    .poll(() => actions(page))
    .toEqual(["preview", "preview", ["discard", "token-1"]]);
  await expect(page.locator("dialog[open]")).toHaveCount(0);
});
