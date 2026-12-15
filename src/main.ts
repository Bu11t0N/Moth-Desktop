import { icon, moth } from "./artwork";
import { homeHtml } from "./home";
import { escapeHtml } from "./text";
import { settingsHtml, bindSettingsIndex } from "./settingsIndex";
import {bindProxy} from "./proxy";
import {bindAutostart} from "./autostart";
import {diagnosticsHtml,bindDiagnostics} from "./diagnostics";
import { developerHtml, bindDeveloper } from "./developer";
import { invoke } from "@tauri-apps/api/core";
import {aboutHtml,bindAbout} from "./about";
import {trafficHtml,bindTraffic} from "./traffic";
import {guardBanner,bindGuard,refreshGuard,guardEnabled,guardVerified,guardKnownOff} from "./guard";
import { applyPreferences, observeLocalization, currentLanguage } from "./preferences";
import { bindNetworkSettings } from "./settings";
import { bindExperience, experiencePreferences, syncTrayPreferences, watchSystemAppearance } from "./experience";
import { bindBackup } from "./backup";
import { bindClash, clashDialog, clashPanel, tryOpenClashPreview } from "./clash";
import { libraryHtml, bindLibrary, importReviewDialogs } from "./library";
import { providerReminders } from "./provider";
import { bindServerList, clearMeasurement, recentlyMeasuredServer } from "./serverList";
import { bindServerActions } from "./serverActions";
import { bindServerImport } from "./serverImport";
import { isClientLink } from "./clientLinks";
import "./style.css";
import "./home.css";
import { listen } from "@tauri-apps/api/event";
import { updateMonitor, bindUpdates, startUpdater } from "./updater";
import {
  call,
  exitApp,
  empty,
  native,
  serviceStatus,
  tunnel,
  type ServiceHealth,
  type TunnelState,
  type Snapshot,
} from "./api";

const app = document.querySelector<HTMLDivElement>("#app")!;
observeLocalization(app);
let state: Snapshot = structuredClone(empty);
watchSystemAppearance(() => state.settings, refreshView);
let page: "home" | "servers" | "settings" | "activity" | "diagnostics" | "updates" | "about" = "home";
let busy = false;
let error = "";
let serviceMessage = "Ещё не проверена";
let serviceChecking = false;
let serviceGeneration = 0;
let serviceHealth: ServiceHealth | null = null;
let vpn: TunnelState = {
  phase: "disconnected",
  ownedByCaller: false,
  error: null,
};
let vpnBusy = false;
let vpnOperation = 0;
let vpnRevision = 0;
let vpnRenderPending = false;
let serviceAvailable = false;
let vpnMessage = native
  ? "Проверяем службу VPN…"
  : "Открой настольное приложение";

// Status polls must never discard an in-progress proxy edit or steal focus.
function refreshView() {
  if (app.querySelector("dialog[open]")) {
    vpnRenderPending=true;
    return;
  }
  vpnRenderPending=false;
  const form=app.querySelector<HTMLFormElement>("[data-proxy-form]");
  const draft=form ? new FormData(form) : null;
  const field=document.activeElement;
  const focused=field instanceof HTMLElement && form?.contains(field) ? field.getAttribute("name") : null;
  const position=field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement ? field.selectionStart : null;
  render();
  const next=app.querySelector<HTMLFormElement>("[data-proxy-form]");
  if (!draft || !next) return;
  for (const control of Array.from(next.elements)) {
    if (!(control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement || control instanceof HTMLSelectElement)) continue;
    if (control instanceof HTMLInputElement && control.type==="checkbox") control.checked=draft.has(control.name);
    else if (draft.has(control.name)) control.value=String(draft.get(control.name));
    if (control.name===focused) {
      control.focus({preventScroll:true});
      if (position!==null && (control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement))
        control.setSelectionRange(position,position);
    }
  }
}

function render() {
  applyPreferences(app,state.settings);
  if (updateMonitor) {
    app.innerHTML = `<main class="update-monitor"><h1>Moth</h1><div data-updates></div></main>`;
    bindUpdates(app, state.version);
    applyPreferences(app,state.settings);
    return;
  }
  const linux = state.capabilities.platform === "linux";
  const warning = page === "servers" ? state.importWarning : undefined;
  const installationHint = linux
    ? "Установите пакет Moth .deb. Перед обновлением отключите VPN и выйдите из приложения."
    : "Запустите установщик Moth. Для portable-пакета доступен Install-Service.cmd.";
  const selected = state.profiles.find((p) => p.id === state.selected);
  const proxyMode = vpn.mode === "proxy";
  const t=(ru:string,en:string)=>currentLanguage()==="en"?en:ru;
  const proxyHeading = {disconnected:t("Прокси отключён","Proxy disconnected"),connecting:t("Подключение прокси…","Connecting proxy…"),connected:vpn.error?t("Проверка прокси не прошла","Proxy verification failed"):t("HTTP/SOCKS прокси подключён","HTTP/SOCKS proxy connected"),disconnecting:t("Отключение прокси…","Disconnecting proxy…"),failed:t("Соединение прокси прервано","Proxy connection interrupted")}[vpn.phase];
  const connected = vpn.phase === "connected" && serviceAvailable && !vpn.error;
  const active =
    vpn.phase === "connected" || vpn.phase === "connecting" || vpn.phase === "disconnecting" || (vpn.phase === "failed" && vpn.ownedByCaller);
  const canCancel = vpnBusy && vpn.phase === "connecting" && vpn.ownedByCaller;
  const heading = !serviceAvailable ? "Служба недоступна" : proxyMode ? proxyHeading : {
    disconnected: "VPN отключён",
    connecting: "Подключение VPN…",
    connected: vpn.error ? "Ошибка проверки VPN" : "VPN подключён",
    disconnecting: "Отключение VPN…",
    failed: vpn.ownedByCaller ? "Восстановление подключения…" : "Ошибка VPN",
  }[vpn.phase];
  const protection = connected && proxyMode
    ? t("Проверен HTTP/SOCKS канал · системный TUN не создан", "HTTP/SOCKS channel verified · no system TUN")
    : !connected ? "VPN сейчас не защищает трафик"
    : guardVerified() ? "Туннель проверен · kill switch включён"
    : guardKnownOff() ? "Туннель проверен · kill switch выключен"
    : "Туннель проверен · kill switch не подтверждён";
  const disabled = !native || !serviceAvailable || (vpnBusy && !canCancel) ||
    (active && !vpn.ownedByCaller) || (!active && !selected);
  const action = canCancel ? "Отменить подключение" : vpnBusy ? "Выполняем…" : active ? "Отключить" : "Подключить";
  app.innerHTML = `<div class="shell">
    <aside class="sidebar"><a class="brand" href="#" aria-label="Мотылёк, главная"><span class="brand-mark">${moth}</span><span>${t("Мотылёк","Moth")}</span></a>
      <nav aria-label="Разделы">${(
        [
          ["home", "Главная"],
          ["servers", "Серверы"],
          ["activity", "Статистика"],
          ["settings", "Настройки"],
          ["diagnostics", "Диагностика"],
          ["updates", t("Обновления", "Updates")],
          ["about", "О приложении"],
        ] as const
      )
        .map(
          ([key, title]) =>
            `<button class="nav-item ${page === key ? "active" : ""}" data-page="${key}" ${page === key ? 'aria-current="page"' : ""}>${icon(key)}${title}${key === "servers" ? `<span class="count">${state.profiles.length}</span>` : key === "updates" ? '<span aria-hidden="true" class="version-dot" data-update-marker hidden></span>' : ""}</button>`,
        )
        .join("")}</nav>
      <div class="sidebar-bottom">
        <button class="app-quit" ${native ? "" : "disabled"}>${icon("quit")}${guardEnabled()?"Выйти, сохранить блокировку":"Выйти"}</button>
        <small>Moth <span class="build-badge">${escapeHtml(state.version)}</span> · ${!native ? "Preview" : linux ? "Linux x86_64" : "Windows x64"}</small>
      </div>
    </aside>
    <main class="view-${page}">
    ${!native ? '<div class="preview-note">Просмотр интерфейса в браузере. Профили и подключение доступны только в настольном приложении.</div>' : ""}
    ${error ? `<div class="error" role="alert">${escapeHtml(error)}</div>` : ""}
    ${warning ? `<p class="provider-notice" role="status">${t(
      `Пропущено ссылок: ${warning.skipped}. Строка ${warning.firstLine}: ${escapeHtml(warning.reason)}`,
      `Skipped links: ${warning.skipped}. First unsupported or invalid link on line ${warning.firstLine}.`,
    )}</p>` : ""}
    ${guardBanner()}${page === "home" ? providerReminders(state) : ""}<section class="content">
    ${
      page === "home"
        ? homeHtml({state,selected,vpn,connected,available:serviceAvailable,heading,message:vpnMessage,protection,disabled,action})
        : page === "servers"
          ? libraryHtml(state, {busy, active}) + clashPanel(state, active, vpn.ownedByCaller)
          : page === "activity" ? trafficHtml()
          : page === "diagnostics" ? `${diagnosticsHtml()}${developerHtml()}<article class="settings-card"><h2>Служба VPN</h2><div class="setting"><span>Системный VPN</span><strong>${state.capabilities.systemTunnel && serviceAvailable && serviceHealth?.protocol === 2 && serviceHealth.systemTunnel && serviceHealth.engines.length > 0 && serviceHealth.engines.every((e) => e.available) ? "Доступен через службу" : "Не подтверждён"}</strong></div><p class="muted" role="status" aria-label="Состояние службы">${escapeHtml(serviceMessage)}</p>${serviceHealth ? `<div class="setting"><span>Протокол управления</span><strong>${serviceHealth.protocol === 2 ? "Совместим · IPC 2" : "Несовместим"}</strong></div>${serviceHealth.engines.map((e) => `<div class="setting"><span>Ядро службы: ${escapeHtml(e.name)}</span><strong>${escapeHtml(e.version)} · ${e.available ? "Проверено" : "Недоступно"}</strong></div>`).join("")}` : ""}<button class="button subtle service-refresh" ${serviceChecking ? "disabled" : ""}>${serviceChecking ? "Проверяем…" : "Проверить связь со службой"}</button><p class="muted">${t("Для VPN нужна служба Moth с протоколом IPC 2.","VPN requires the Moth IPC 2 service.")} ${installationHint}</p>
          <p class="muted">${linux ? "Крестик сворачивает окно в трей, а при отсутствии трея — на панель задач." : "Крестик сворачивает Moth в трей."} Для остановки VPN и завершения приложения выберите «Выйти» внизу окна или «Выход» в трее.</p></article>`
          : page === "updates" ? `<div class="page-heading"><div><p class="eyebrow">MOTH DESKTOP</p><h1>${t("Обновления", "Updates")}</h1></div></div><div data-updates></div>`
          : page === "about" ? aboutHtml(state)
          : settingsHtml(state)
    }
    </section></main></div>
    <dialog id="import-dialog"><form id="import-form"><div class="dialog-heading"><div><p class="eyebrow">ИМПОРТ</p><h2>Добавить серверы</h2></div><button type="button" class="close" aria-label="Закрыть">×</button></div><label for="server-links">Ссылки серверов</label><textarea id="server-links" required rows="6" autocomplete="off" spellcheck="false" placeholder="vless://… или trojan://…"></textarea><p class="dialog-help">По одной ссылке на строку, Base64-список, Clash YAML или поддерживаемый JSON. Для URL провайдера используйте «Добавить подписку».</p><p class="dialog-help">Ссылки Moth, v2rayNG, Happ, Hiddify и sing-box откроются для подтверждения.</p><p id="import-error" class="dialog-error" role="alert"></p><div class="dialog-actions"><button type="button" class="button subtle close">Отмена</button><button class="button" type="submit">Импортировать</button></div></form></dialog>
    ${importReviewDialogs()}`;
  applyPreferences(app,state.settings);
  app.insertAdjacentHTML("beforeend", clashDialog());
  bindClash(app, (next) => { state = next; page = "servers"; render(); }, (next) => {
    ++vpnRevision;
    vpn = next;
    updateVpnMessage();
    render();
  });
  bindExperience(app, state.settings, render);
  bindNetworkSettings(app,state,(next)=>{state=next;render();},render);
  bindGuard(app,render);
  bindTraffic(app);
  bindDiagnostics(app);
  bindDeveloper(app);
  bindAbout(app);
  bindAutostart(app);
  bindProxy(app,(next)=>{state=next;render();});
  bindBackup(app,(next)=>{state=next;render();});
  const previewClientLink = bindLibrary(
    app, state, (next) => { state = next; render(); }, render,
    (e) => { error = message(e); render(); },
    (next) => { state = next; page = "servers"; error = ""; render(); },
  );
  bindServerList(app, state, render, (next) => { state = next; render(); },
    () => !busy && !vpnBusy && (vpn.phase === "disconnected" || (vpn.phase === "failed" && !vpn.ownedByCaller)),
    (e) => { error = message(e); render(); },
  );
  app.querySelector<HTMLAnchorElement>(".brand")!.onclick = (e) => {
    e.preventDefault();
    page = "home";
    render();
    window.scrollTo(0, 0);
  };
  if (page === "settings") bindSettingsIndex(app);
  bindUpdates(app, state.version, page === "updates");
  const quitButton = app.querySelector<HTMLButtonElement>(".app-quit");
  if (quitButton) quitButton.onclick = async () => {
    try { await exitApp(); }
    catch (e) { error = message(e); render(); }
  };
  app.querySelectorAll<HTMLButtonElement>("[data-page], [data-go]").forEach(
    (b) =>
      (b.onclick = () => {
        page = (b.dataset.page || b.dataset.go) as typeof page;
        error = "";
        render();
        window.scrollTo(0, 0);
        if (b.dataset.subscription) {
          const id = CSS.escape(b.dataset.subscription);
          const details = app.querySelector<HTMLDetailsElement>(
            `[data-source-refresh="${id}"]`,
          )?.closest("article")?.querySelector("details");
          if (details) {
            details.open = true;
            details.querySelector("summary")?.focus({preventScroll:true});
            details.scrollIntoView({block:"nearest"});
          }
        } else if (b.dataset.go === "servers") {
          app.querySelector<HTMLInputElement>("#server-search")?.focus({preventScroll:true});
        }
      }),
  );
  const serviceButton =
    app.querySelector<HTMLButtonElement>(".service-refresh");
  if (serviceButton)
    serviceButton.onclick = async () => {
      if (serviceChecking) return;
      const generation = ++serviceGeneration;
      serviceChecking = true;
      render();
      try {
        const health = await serviceStatus();
        if (generation !== serviceGeneration) return;
        serviceHealth = health;
        serviceMessage =
          health.protocol === 2
            ? `Связь установлена · ${health.version} · протокол ${health.protocol}`
            : `Несовместимый протокол службы · ${health.protocol}`;
      } catch (e) {
        if (generation !== serviceGeneration) return;
        serviceHealth = null;
        serviceMessage = message(e);
      } finally {
        if (generation === serviceGeneration) {
          serviceChecking = false;
          render();
        }
      }
    };
  const connectButton = app.querySelector<HTMLButtonElement>(".connect");
  if (connectButton)
    connectButton.onclick = async () => {
      if (vpnBusy && !canCancel) return;
      const operation = ++vpnOperation;
      ++vpnRevision;
      vpnBusy = true;
      error = "";
      render();
      try {
        const chosen = !active ? recentlyMeasuredServer(state) : undefined;
        if (chosen && chosen !== state.selected) {
          const selected = await call("select_server", { id: chosen, automatic: true });
          if (operation !== vpnOperation) return;
          state = selected;
        }
        const next = await tunnel(
          active ? "disconnect_vpn" : "connect_vpn",
          active ? undefined : state.selected || undefined,
        );
        if (operation !== vpnOperation) return;
        ++vpnRevision;
        vpn = next;
        updateVpnMessage();
      } catch (e) {
        if (operation === vpnOperation) error = message(e);
      } finally {
        if (operation === vpnOperation) {
          ++vpnRevision;
          vpnBusy = false;
          render();
        }
      }
    };
  const dialog = app.querySelector<HTMLDialogElement>("#import-dialog")!;
  bindServerImport(dialog);
  bindServerActions(app, state, busy, active, (next, clearProbe) => {
    if (clearProbe) clearMeasurement(clearProbe);
    state = next;
    error = "";
    render();
  });
  app
    .querySelectorAll<HTMLButtonElement>("[data-import]")
    .forEach((b) => (b.onclick = () => dialog.showModal()));
  dialog
    .querySelectorAll<HTMLButtonElement>(".close")
    .forEach((b) => (b.onclick = () => dialog.close()));
  dialog.addEventListener("close", () => {
    dialog.querySelector<HTMLTextAreaElement>("textarea")!.value = "";
    dialog.querySelector("#import-error")!.textContent = "";
  });
  app.querySelector<HTMLFormElement>("#import-form")!.onsubmit = async (e) => {
    e.preventDefault();
    if (busy) return;
    busy = true;
    const submit = dialog.querySelector<HTMLButtonElement>("[type=submit]")!;
    submit.disabled = true;
    try {
      const field = dialog.querySelector<HTMLTextAreaElement>("textarea")!;
      const text = field.value;
      if (isClientLink(text)) {
        await previewClientLink(dialog, field);
        return;
      }
      // Only a definitive non-policy result may fall through to node import.
      // Errors (including mixed formats) leave the dialog and library intact.
      if (native && await tryOpenClashPreview(app, {text}, dialog)) return;
      state = await call("import_servers", {
        text,
      });
      dialog.close();
      page = "servers";
      error = "";
    } catch (e) {
      dialog.querySelector("#import-error")!.textContent = message(e);
    } finally {
      busy = false;
      submit.disabled = false;
      if (!app.querySelector("dialog[open]")) render();
    }
  };
  app
    .querySelectorAll<HTMLButtonElement>("[data-select]")
    .forEach(
      (b) => (b.onclick = () => run("select_server", { id: b.dataset.select })),
    );
}
const message = (e: unknown) =>
  e instanceof Error
    ? e.message
    : typeof e === "string"
      ? e
      : "Не удалось выполнить действие";
async function run(command: string, args: Record<string, unknown>) {
  if (busy) return;
  busy = true;
  render();
  try {
    state = await call(command, args);
    error = "";
  } catch (e) {
    error = message(e);
  } finally {
    busy = false;
    render();
  }
}
void startUpdater().then(() => {
render();
if (updateMonitor) return;
if (native && experiencePreferences().logLevel !== "INFO") void invoke("set_diagnostic_level", {level:experiencePreferences().logLevel}).catch(()=>{});
void refreshVpn();
return call("get_snapshot")
  .then((next) => {
    state = next;
    syncTrayPreferences(state.settings);
    render();
  })
  .catch((e) => {
    error = message(e);
    render();
  });
});

function updateVpnMessage() {
  if(vpn.error==="portUnavailable"){vpnMessage=currentLanguage()==="en"?"The proxy address is unavailable or its port is occupied. Change the address/port and reconnect.":"Адрес прокси недоступен или порт занят. Измените адрес/порт и подключитесь заново.";return;}
  if(vpn.mode==="proxy") {
    const en=currentLanguage()==="en";
    vpnMessage=vpn.phase==="connected"?(en?"Only configured applications use this proxy. Other traffic follows the OS network settings.":"Через прокси идут только настроенные на него приложения. Остальной трафик следует сетевым настройкам ОС."):
      vpn.phase==="connecting"?(en?"Starting authenticated HTTP/SOCKS and checking access through it…":"Запускаем авторизованный HTTP/SOCKS и проверяем доступ через него…"):
      vpn.phase==="failed"?(en?"Proxy channel interrupted. Native downloads remain blocked until reconnect or explicit disconnect.":"Канал прокси прерван. Загрузки Moth заблокированы до переподключения или явного отключения."):
      (en?"Proxy is not connected.":"Прокси не подключён.");return;
  }
  if(vpn.phase==="failed"&&vpn.ownedByCaller){vpnMessage="Служба восстанавливает подключение. Можно остановить восстановление кнопкой отключения.";return;}
  if(vpn.phase==="connected"&&vpn.error){vpnMessage="Туннель работает, но проверка HTTPS-доступа не прошла. Доступность VPN не подтверждена.";return;}
  vpnMessage = {
    disconnected: "Выбери сервер и подключись.",
    connecting: "Создаём туннель и проверяем HTTPS через него…",
    connected: vpn.ownedByCaller
      ? "Служба подтверждает работу обоих сетевых ядер."
      : "VPN включён другой учётной записью.",
    disconnecting: "Отключаем туннель…",
    failed: "Туннель отключён. Проверь сервер и подключись снова.",
  }[vpn.phase];
}
async function refreshVpn() {
  if (updateMonitor) return;
  if (!native) return;
  const before = JSON.stringify([
    vpn,
    serviceAvailable,
    vpnMessage,
    serviceHealth,
    serviceMessage,
    serviceChecking,
  ]);
  const revision = vpnRevision;
  try {
    const next = await tunnel("tunnel_status");
    if (
      !next ||
      ![
        "disconnected",
        "connecting",
        "connected",
        "disconnecting",
        "failed",
      ].includes(next.phase)
    )
      throw new Error(
        "Требуется совместимая служба Moth из установочного пакета.",
      );
    if (revision !== vpnRevision) return;
    vpn = next;
    if (!serviceAvailable && !serviceHealth)
      serviceMessage = "Версии службы ещё не проверены";
    serviceAvailable = true;
    updateVpnMessage();
  } catch (e) {
    if (revision !== vpnRevision) return;
    serviceAvailable = false;
    ++serviceGeneration;
    serviceChecking = false;
    serviceHealth = null;
    serviceMessage = message(e);
    vpnMessage = message(e) + ". Проверьте установку службы Moth.";
  }
  if (
    before !==
      JSON.stringify([
        vpn,
        serviceAvailable,
        vpnMessage,
        serviceHealth,
        serviceMessage,
        serviceChecking,
      ]) ||
    vpnRenderPending
  ) {
    refreshView();
  }
}
let refreshing = false;
setInterval(async () => {
  if (refreshing) return;
  refreshing = true;
  try {
    await refreshVpn();
    if(await refreshGuard()) refreshView();
  } finally {
    refreshing = false;
  }
}, 1500);

if (native) {
  void listen<string>("moth-tray-error", (event) => {
    error = event.payload;
    render();
  }).catch(() => {});
}

if(native)void listen("moth-library-changed",async()=>{try{state=await call("get_snapshot");refreshView();}catch(e){error=message(e);}});
