import { test, expect, type Page } from "@playwright/test";

type Mode = "normal" | "cancel" | "reject" | "leave" | "current";
async function open(page: Page, mode: Mode) {
  await page.addInitScript((scenario) => {
    const win = window as typeof window & {
      isTauri: boolean;
      __TAURI_INTERNALS__: unknown;
      commands: string[];
      finish: () => void;
    };
    win.isTauri = true;
    win.commands = [];
    const update = {
      version: "2.0.0",
      notes: "<b>release notes</b>",
      file: "Moth-2.0.0-windows-x64-setup.exe",
      size: 4194304,
    };
    const status = (phase: string, downloaded = 0) => ({
      phase,
      downloaded,
      total: update.size,
      update,
      error: null,
    });
    let event: ((event: unknown) => void) | undefined;
    let cancelled = false;
    win.__TAURI_INTERNALS__ = {
      transformCallback: (callback: unknown) => callback,
      invoke: async (
        cmd: string,
        args: { event?: string; handler?: typeof event } = {},
      ) => {
        if (cmd === "plugin:event|listen") {
          if (args.event === "moth-update-progress") event = args.handler;
          return 1;
        }
        if (cmd === "update_monitor_mode") return false;
        if (cmd === "tunnel_status")
          return { phase: "disconnected", ownedByCaller: false, error: null };
        if (cmd === "get_snapshot")
          return {
            profiles: [],
            selected: null,
            version: "1.9.9",
            engines: [],
            capabilities: {
              platform: "windows",
              secureStorage: true,
              systemTunnel: true,
              killSwitch: false,
            },
            settings: { language: "en", theme: "light" },
          };
        if (cmd === "update_status")
          return win.commands.includes("install_update")
            ? status("ready", update.size)
            : { ...status(""), update: null };
        if (
          [
            "check_updates",
            "download_update",
            "cancel_update",
            "install_update",
          ].includes(cmd)
        )
          win.commands.push(cmd);
        if (cmd === "check_updates")
          return scenario === "current"
            ? { ...status("current"), update: null }
            : status("available");
        if (cmd === "download_update") {
          if (scenario === "reject")
            throw "Подпись обновления не прошла проверку";
          if (scenario === "cancel" || scenario === "leave") {
            event?.({ payload: status("downloading", update.size / 4) });
            await new Promise<void>((resolve) => {
              win.finish = resolve;
            });
          }
          return cancelled ? status("cancelled") : status("ready", update.size);
        }
        if (cmd === "cancel_update") {
          cancelled = true;
          win.finish();
          return;
        }
        if (cmd === "install_update")
          throw "Установка не разрешена или не удалось запустить updater";
      },
    };
  }, mode);
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await expect.poll(() => commands(page)).toEqual([]);
  await page.getByRole("button", { name: "Updates", exact: true }).click();
}

const commands = (page: Page) => page.evaluate(() => (window as any).commands);
const proceed = (page: Page) =>
  page.getByRole("button", { name: "Download and install" }).click();

test("opening Updates checks once, then explicit install only after a verified download", async ({
  page,
}) => {
  await open(page, "normal");
  const card = page.locator(".update-card");
  await expect(card).toContainText("1.9.9");
  await expect(card).toContainText("2.0.0");
  await expect(card).toContainText("4.0 MiB");
  await expect(card).toContainText("<b>release notes</b>");
  await expect(card.locator(".update-notes b")).toHaveCount(0);
  await expect(card).toContainText("VPN");
  await page.screenshot({
    path: test.info().outputPath("updates.png"),
    fullPage: true,
  });
  expect(await commands(page)).toEqual(["check_updates"]);
  await proceed(page);
  await expect(card.getByRole("alert")).toContainText("Installation");
  expect(await commands(page)).toEqual([
    "check_updates",
    "download_update",
    "install_update",
  ]);
  await card
    .getByRole("button", { name: "Install update", exact: true })
    .click();
  expect(await commands(page)).toEqual([
    "check_updates",
    "download_update",
    "install_update",
    "install_update",
  ]);
});

test("cancel aborts a live download and does not invoke installation", async ({
  page,
}) => {
  await open(page, "cancel");
  await proceed(page);
  await expect(page.getByRole("progressbar")).toHaveAttribute(
    "value",
    "1048576",
  );
  await expect(page.locator(".update-card")).toContainText("25%");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(page.getByRole("progressbar")).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Download and install" }),
  ).toBeEnabled();
  expect(await commands(page)).toEqual([
    "check_updates",
    "download_update",
    "cancel_update",
  ]);
});

test("failed signature never launches the installer", async ({ page }) => {
  await open(page, "reject");
  await proceed(page);
  await expect(page.locator(".update-card").getByRole("alert")).toContainText(
    "signature",
  );
  expect(await commands(page)).toEqual(["check_updates", "download_update"]);
});

test("switching tabs during a download keeps the file but not automatic installation", async ({
  page,
}) => {
  await open(page, "leave");
  await proceed(page);
  await expect(page.getByRole("progressbar")).toBeVisible();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.evaluate(() => (window as any).finish());
  await page.getByRole("button", { name: "Updates", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Install update", exact: true }),
  ).toBeEnabled();
  expect(await commands(page)).toEqual(["check_updates", "download_update"]);
});

test("no newer signed release means no download or install action", async ({
  page,
}) => {
  await open(page, "current");
  await expect(page.locator(".update-card")).toContainText(
    "No new signed updates",
  );
  await expect(
    page.locator("[data-update=download_update],[data-update=install_update]"),
  ).toHaveCount(0);
  expect(await commands(page)).toEqual(["check_updates"]);
});

test("the smallest desktop layout keeps navigation and version information readable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await open(page, "normal");
  await expect(
    page.getByRole("button", { name: "Download and install" }),
  ).toBeVisible();
  const about = page.locator("nav [data-page=about]");
  await expect(about).toBeInViewport();
  const link = await about.boundingBox();
  const version = await page.locator(".sidebar-bottom").boundingBox();
  expect(link!.y + link!.height).toBeLessThanOrEqual(version!.y);
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(800);
  await page.screenshot({
    path: test.info().outputPath("updates-compact.png"),
    fullPage: true,
  });
});
