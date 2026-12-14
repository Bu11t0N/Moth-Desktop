import { test, expect, type Page } from "@playwright/test";

// Precomputed standard QR encoding for the synthetic URI below.
const uri = "trojan://fake@example.test:443";
const matrix =
  "1111111011001010001111111 1000001011000010101000001 1011101001010101101011101 1011101000001110001011101 1011101010101100001011101 1000001011100000001000001 1111111010101010101111111 0000000011001000000000000 1110011011010000011110011 0110100110010101101101101 0110001011111101001000001 0000010010110000101111001 1000011101100001101101011 0001010001110001101000111 1111001100011101111001001 0000000111101010010111000 1100111101110011111111001 0000000010011100100010011 1111111000010001101010101 1000001011110001100011001 1011101001010001111111000 1011101000011011010011110 1011101010110100110111011 1000001010001000101010000 1111111011011000100100001";

async function open(page: Page) {
  await page.addInitScript((data) => {
    localStorage.setItem("moth.experience.v1", JSON.stringify({ editServers: true }));
    const w = window as any;
    w.isTauri = true;
    w.exportsSent = [];
    const profile = {
      id: "one",
      name: "One",
      host: "example.test",
      port: 443,
      protocol: "Trojan",
      transport: "TCP",
      security: "TLS",
    };
    const profiles = [profile];
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args: any) => {
        if (cmd === "export_server") {
          w.exportsSent.push(args);
          return args.qr
            ? {
                width: 25,
                cells: data.replaceAll(" ", "").split("").map(Number),
              }
            : null;
        }
        if (cmd === "rename_server") profile.name = args.name;
        if (cmd === "server_edit_template")
          return JSON.stringify({
            name: profile.name,
            host: profile.host,
            port: profile.port,
          });
        if (cmd === "save_server_edit") {
          const input = JSON.parse(args.input);
          if (!input.port) throw "invalidServerEdit";
          if (args.duplicate)
            profiles.push({
              ...profile,
              id: "two",
              name: input.name,
              port: input.port,
            });
          else profile.port = input.port;
        }
        return {
          profiles,
          selected: "one",
          version: "0.4.0",
          engines: [],
          capabilities: {
            platform: "windows",
            secureStorage: true,
            systemTunnel: false,
            killSwitch: false,
          },
        };
      },
    };
  }, matrix);
  await page.goto("/");
  await page.locator("[data-page=servers]").first().click();
  await expect(page.locator("[data-server-id=one]")).toBeVisible();
}

test("single-server export is opt-in and its QR image imports locally", async ({
  page,
}) => {
  await open(page);
  await page.locator("[data-server-id=one]").click({ button: "right" });
  await page.getByText("Ссылка и QR-код").click();
  await expect(page.getByText(/содержат данные авторизации/)).toBeVisible();
  expect(await page.evaluate(() => (window as any).exportsSent)).toHaveLength(
    0,
  );
  await page.getByText("Копировать ссылку", { exact: true }).click();
  await expect(page.getByText("Ссылка скопирована.")).toBeVisible();
  expect(await page.evaluate(() => (window as any).exportsSent)).toEqual([
    { id: "one", qr: false, confirmed: true },
  ]);
  await page.getByText("Показать QR-код").click();
  const canvas = page.locator("dialog canvas");
  await expect(canvas).toBeVisible();
  const png = await canvas.evaluate(
    (el: HTMLCanvasElement) => el.toDataURL().split(",")[1],
  );
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect(canvas).toHaveCount(0);
  await page.locator("[data-import]").first().click();
  await page.locator("#import-dialog input[accept*=png]").setInputFiles({
    name: "sample.png",
    mimeType: "image/png",
    buffer: Buffer.from(png, "base64"),
  });
  await expect(page.locator("#server-links")).toHaveValue(uri);
  await page.keyboard.press("Escape");
  await expect(page.locator("#server-links")).toHaveValue("");
});

test("clipboard is read only after a click and Shift+F10 opens the server menu", async ({
  page,
}) => {
  await page.addInitScript((value) => {
    Object.defineProperty(navigator, "clipboard", {
      value: {
        readText: async () => value,
      },
    });
  }, uri);
  await open(page);
  await page.locator("[data-select=one]").focus();
  await page.keyboard.press("Shift+F10");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.locator("[data-import]").first().click();
  await expect(page.locator("#server-links")).toHaveValue("");
  await page.getByText("Из буфера", { exact: true }).click();
  await expect(page.locator("#server-links")).toHaveValue(uri);
});

test("file input requires import confirmation and preserves the draft on invalid data", async ({
  page,
}) => {
  await page.goto("/");
  await page.locator("[data-import]").first().click();
  const input = page.locator("#import-dialog input[accept*=txt]");
  await input.setInputFiles({
    name: "nodes.txt",
    mimeType: "text/plain",
    buffer: Buffer.from(uri),
  });
  await expect(page.locator("#server-links")).toHaveValue(uri);
  await input.setInputFiles({
    name: "bad.txt",
    mimeType: "text/plain",
    buffer: Buffer.from([255]),
  });
  await expect(page.locator("#import-error")).toContainText("UTF-8");
  await expect(page.locator("#server-links")).toHaveValue(uri);
});

test("keyboard menu renames, rejects invalid JSON fields and creates an independent copy", async ({
  page,
}) => {
  await open(page);
  const menu = page.locator("[data-server-actions=one]");
  await menu.focus();
  await page.keyboard.press("Enter");
  await page.getByText("Переименовать", { exact: true }).click();
  await page
    .getByLabel("Название сервера", { exact: true })
    .fill("<b>Renamed</b>");
  await page
    .getByRole("dialog")
    .getByText("Сохранить", { exact: true })
    .click();
  await expect(page.locator(".server-row h3")).toHaveText("<b>Renamed</b>");
  await menu.click();
  await page.getByText("Создать копию в «Моих серверах»").click();
  const editor = page.getByLabel("Параметры сервера JSON");
  const draft = JSON.parse(await editor.inputValue());
  const create = page.getByRole("button", {
    name: "Создать копию",
    exact: true,
  });
  await editor.fill(JSON.stringify({ ...draft, port: 0 }));
  await create.click();
  await expect(page.getByText(/Проверьте JSON/)).toBeVisible();
  await editor.fill(JSON.stringify({ ...draft, port: 8443 }));
  await create.click();
  await expect(page.locator("[data-server-id=two]")).toContainText("8443");
  await expect(page.locator("[data-server-id=one] h3")).toHaveText(
    "<b>Renamed</b>",
  );
});
