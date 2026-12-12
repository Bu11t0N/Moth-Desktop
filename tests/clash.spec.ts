import { test, expect } from "@playwright/test";

test("an incompatible Clash policy needs an explicit nodes-only choice", async ({ page }) => {
  await page.addInitScript(() => {
    const host = window as unknown as {
      isTauri: boolean;
      __TAURI_INTERNALS__: unknown;
      imports: unknown[];
    };
    host.isTauri = true;
    host.imports = [];
    const snapshot = {
      profiles: [], selected: null, version: "0.3.8", engines: [],
      capabilities: { platform: "windows", secureStorage: true, systemTunnel: true, killSwitch: true },
    };
    host.__TAURI_INTERNALS__ = {
      invoke: async (command: string, args?: Record<string, unknown>) => {
        if (command === "update_monitor_mode") return false;
        if (command === "tunnel_status") return { phase: "disconnected", ownedByCaller: false, error: null };
        if (command === "preview_clash") {
          if (typeof args?.text !== "string" || !args.text.includes("synthetic-only")) throw "Missing document";
          return { token: "fixture", summary: {
            canApply: false, nodeOnlyCount: 1, nodes: [{name: "<img src=x>", kind: "http"}],
            groups: [], providers: [], rules: [], dnsMode: null, dnsFields: [], managedFields: [],
            issues: [{field: "external-controller", reason: "Unsupported field"}],
          } };
        }
        if (command === "apply_clash") host.imports.push(args);
        return snapshot;
      },
    };
  });
  await page.goto("/");
  await page.locator('[data-page="servers"]').first().click();
  await page.locator("[data-clash-file]").setInputFiles({
    name: "fixture.yaml", mimeType: "text/yaml", buffer: Buffer.from("proxies: # synthetic-only"),
  });
  await page.locator("[data-clash-file-form] button").click();
  const dialog = page.getByRole("dialog", { name: "Предпросмотр Clash" });
  await expect(dialog.getByText("external-controller", { exact: true })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Сохранить профиль целиком" })).toBeDisabled();
  await expect(dialog.locator("img")).toHaveCount(0);
  await expect(dialog.getByText("synthetic-only")).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { imports: unknown[] }).imports)).toEqual([]);
  await dialog.getByRole("button", {name: "Закрыть"}).click();
  await expect(dialog).not.toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { imports: unknown[] }).imports)).toEqual([]);
  await page.locator("[data-clash-file-form] button").click();
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Только совместимые узлы" }).click();
  await expect(dialog).not.toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { imports: unknown[] }).imports)).toEqual([
    { token: "fixture", name: "Clash", nodesOnly: true },
  ]);
});

test("Add server imports an engine configuration with DNS and connects the selected node", async ({ page }) => {
  const text = JSON.stringify({
    dns: {servers: ["1.1.1.1"]},
    route: {rules: [{protocol: "dns", action: "hijack-dns"}]},
    outbounds: [{type: "socks", tag: "Demo", server: "127.0.0.1", server_port: 1080}],
  });
  await page.addInitScript(expected => {
    const w = window as unknown as {isTauri: boolean; __TAURI_INTERNALS__: unknown; actions: string[]};
    w.isTauri = true;
    w.actions = [];
    let imported = false, selected = false, connected = false;
    const profile = {id:"demo", name:"Demo", host:"127.0.0.1", port:1080, protocol:"SOCKS", transport:"TCP", security:"None"};
    const snapshot = () => ({profiles: imported ? [profile] : [], selected: selected ? "demo" : null,
      version:"0.3.8", engines:[], capabilities:{platform:"windows",systemTunnel:true,secureStorage:true,killSwitch:true}});
    w.__TAURI_INTERNALS__ = {invoke: async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "update_monitor_mode") return false;
      if (cmd === "preview_clash") {
        if (typeof args?.text === "string" && args.text.includes('"proxy-groups"'))
          throw "Mixed Clash and engine configuration";
        return null;
      }
      if (cmd === "import_servers") { if (args?.text !== expected) throw "wrong payload"; imported=true; w.actions.push(cmd); }
      if (cmd === "select_server") { if (args?.id!=="demo" || !imported) throw "wrong node"; selected=true; w.actions.push(cmd); }
      if (cmd === "connect_vpn") { if (args?.id!=="demo" || !selected) throw "wrong node"; connected=true; w.actions.push(cmd); }
      if (cmd === "disconnect_vpn") { connected=false; w.actions.push(cmd); }
      if (cmd === "tunnel_status" || cmd === "connect_vpn" || cmd === "disconnect_vpn")
        return {phase:connected?"connected":"disconnected",ownedByCaller:connected,error:null,mode:"tun"};
      return snapshot();
    }};
  }, text);
  await page.goto("/");
  await page.locator("button[data-import]").first().click();
  await page.locator("#server-links").fill(JSON.stringify({...JSON.parse(text), "proxy-groups": []}));
  await page.locator("#import-form button[type=submit]").click();
  await expect(page.locator("#import-error")).toHaveText("Mixed Clash and engine configuration");
  expect(await page.evaluate(() => (window as unknown as {actions:string[]}).actions)).toEqual([]);
  await page.locator("#server-links").fill(text);
  await page.locator("#import-form button[type=submit]").click();
  await expect(page.locator("[data-select='demo']")).toBeVisible();
  await page.locator("[data-select='demo']").click();
  await page.locator('button[data-page="home"]').click();
  await page.locator(".connect").click();
  await expect(page.getByRole("heading", {name:"VPN подключён", exact:true})).toBeVisible();
  await page.locator(".connect").click();
  await expect(page.getByRole("heading", {name:"VPN отключён", exact:true})).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as {actions:string[]}).actions))
    .toEqual(["import_servers","select_server","connect_vpn","disconnect_vpn"]);
});
