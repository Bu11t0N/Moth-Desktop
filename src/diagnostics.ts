import { invoke } from "@tauri-apps/api/core";
import { native } from "./api";
import { currentLanguage } from "./preferences";
import "./diagnostics.css";

type Event = {
  at: number;
  level: string;
  category: string;
  code: string;
  reason: string | null;
  latencyMs?: number;
};
type Snapshot = { version: string; platform: string; events: Event[] };
type Labels = Record<string, [string, string]>;
const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const levels: Labels = {
  debug: ["Отладка", "Debug"],
  verbose: ["Подробно", "Verbose"],
  info: ["Информация", "Info"],
  warning: ["Предупреждения", "Warnings"],
  error: ["Ошибки", "Errors"],
};
const categories: Labels = {
  connection: ["Подключение", "Connection"],
  probe: ["Проверки", "Probes"],
  import: ["Импорт", "Import"],
  subscription: ["Подписки", "Subscriptions"],
  update: ["Обновления", "Updates"],
  storage: ["Хранилище", "Storage"],
  startup: ["Автозапуск", "Startup"],
  guard: ["Блокировка", "Guard"],
};
const reasons: Labels = {
  probeTls: [
    "Ошибка TLS или проверки сертификата",
    "TLS or certificate verification error",
  ],
  probeTransport: [
    "Сбой транспорта до контрольного адреса",
    "Transport to the check endpoint failed",
  ],
  probeDns: ["Не удалось разрешить имя", "Name resolution failed"],
  probeRemote: [
    "Контрольный сервер вернул неожиданный статус HTTP",
    "Unexpected HTTP status from the check endpoint",
  ],
  probeTimeout: ["Превышено время проверки", "Check timed out"],
  engineUnavailable: [
    "Ядро недоступно или не прошло проверку",
    "Engine unavailable or failed verification",
  ],
  probeFailed: ["Не удалось выполнить проверку", "Check failed"],
  portUnavailable: ["Порт занят или недоступен", "Port in use or unavailable"],
  versionMismatch: [
    "Версия службы несовместима",
    "Incompatible service version",
  ],
  invalidRequest: ["Служба отклонила запрос", "Service rejected the request"],
  invalidProfile: ["Служба отклонила профиль", "Service rejected the profile"],
  busy: ["Служба занята", "Service is busy"],
  tunnelFailed: ["Сбой туннеля", "Tunnel failed"],
  notOwner: [
    "Подключение другой учётной записи",
    "Another account owns the connection",
  ],
  unsupported: ["Не поддерживается", "Unsupported"],
};
const messages: Labels = {
  serviceSample: ["Ответ службы получен", "Service status sampled"],
  counterSample: ["Счётчики подключения получены", "Connection counters observed"],
  autostartEnabled: [
    "Запись автозапуска включена",
    "Startup registration enabled",
  ],
  autostartDisabled: [
    "Собственная запись автозапуска отключена",
    "Owned startup registration disabled",
  ],
  autostartFailed: [
    "Автозапуск не изменён или не подтверждён",
    "Startup registration change failed or is unverified",
  ],
  checkFailed: [
    "Ошибка контрольного запроса при активном подключении",
    "Health request failed while connected",
  ],
  disconnectStarted: ["Начато отключение", "Disconnection started"],
  connectStarted: ["Начато подключение", "Connection started"],
  connectVerified: [
    "Служба подтвердила канал подключения",
    "Service verified the connection channel",
  ],
  connectFailed: [
    "Подключение или проверка туннеля не подтверждены",
    "Connection or tunnel verification failed",
  ],
  disconnected: ["Соединение отключено", "Connection disconnected"],
  recovering: [
    "Служба восстанавливает подключение",
    "Service is recovering the connection",
  ],
  serviceUnavailable: [
    "Связь со службой недоступна; защита не подтверждена",
    "Service is unavailable; protection is unverified",
  ],
  subscriptionStarted: [
    "Начато обновление подписки",
    "Subscription refresh started",
  ],
  subscriptionSucceeded: [
    "Список подписки сохранён",
    "Subscription list saved",
  ],
  subscriptionFailed: [
    "Подписка отклонена; подробности в карточке источника",
    "Subscription refresh rejected; see its source card",
  ],
  updateCheck: [
    "Проверяются подписанные сведения обновления",
    "Checking signed update metadata",
  ],
  updateDownload: [
    "Загружается пакет обновления",
    "Downloading update package",
  ],
  updateInstall: ["Начата установка обновления", "Update installation started"],
  updateSuccess: [
    "Установка обновления завершена",
    "Update installation completed",
  ],
  updateFailed: [
    "Обновление прервано; проверьте состояние установки",
    "Update failed; inspect installation status",
  ],
  storageFailed: [
    "Защищённое хранилище отклонило сохранение",
    "Protected storage rejected a save",
  ],
  guardEnable: [
    "Запрошено включение kill switch",
    "Kill switch activation requested",
  ],
  guardRelease: [
    "Запрошено снятие блокировки Moth",
    "Moth network block release requested",
  ],
  guardVerified: [
    "Изменение правил Moth подтверждено",
    "Moth firewall change verified",
  ],
  guardFailed: [
    "Изменение правил не подтверждено; блокировка может сохраняться",
    "Firewall change unverified; a block may remain",
  ],
  importSucceeded: ["Импорт серверов завершён", "Server import completed"],
  importPartial: [
    "Серверы импортированы, часть ссылок пропущена",
    "Servers imported; some links were skipped",
  ],
  subscriptionPartial: [
    "Подписка обновлена, часть ссылок пропущена",
    "Subscription updated; some links were skipped",
  ],
  importFailed: ["Серверы не импортированы", "Server import failed"],
  probeSucceeded: ["Проверка сервера пройдена", "Server check passed"],
  probeError: ["Не удалось проверить сервер", "Server check failed"],
  updateAvailable: ["Доступно обновление", "Update available"],
  updateCurrent: ["Установлена последняя версия", "Already up to date"],
  updateCancelled: [
    "Загрузка обновления отменена",
    "Update download cancelled",
  ],
  updateReady: ["Обновление готово к установке", "Update ready to install"],
  updateRequested: [
    "Запрошена установка обновления",
    "Update installation requested",
  ],
};

// The native journal is typed. Rebuild the export from known fields rather than
// forwarding an entire IPC response, even if a future version adds context.
function known(labels: Labels, value: unknown): value is string {
  return typeof value === "string" && Object.hasOwn(labels, value);
}
function sanitize(raw: Snapshot): Snapshot {
  if (!Array.isArray(raw?.events)) throw new Error();
  const events: Event[] = [];
  for (const entry of raw.events.slice(-256)) {
    if (
      !entry ||
      !Number.isSafeInteger(entry.at) ||
      entry.at < 0 ||
      entry.at > 8640000000000 ||
      !known(levels, entry.level) ||
      !known(categories, entry.category) ||
      !known(messages, entry.code)
    )
      continue;
    const { at, level, category, code, reason, latencyMs } = entry;
    const event: Event = {
      at,
      level,
      category,
      code,
      reason: known(reasons, reason) ? reason : null,
    };
    if (
      code === "probeSucceeded" &&
      typeof latencyMs === "number" &&
      Number.isSafeInteger(latencyMs) &&
      latencyMs >= 0
    )
      event.latencyMs = latencyMs;
    events.push(event);
  }
  return {
    version:
      typeof raw.version === "string" &&
      /^\d{1,5}\.\d{1,5}\.\d{1,5}$/.test(raw.version)
        ? raw.version
        : "unknown",
    platform:
      raw.platform === "windows" || raw.platform === "linux"
        ? raw.platform
        : "unknown",
    events,
  };
}

function description(row: Event): string {
  const message = t(...messages[row.code]);
  if (row.reason)
    return `${message} · ${t(...reasons[row.reason])} (${row.reason})`;
  return row.latencyMs === undefined
    ? message
    : `${message} · ${row.latencyMs} ${t("мс", "ms")}`;
}
function plainText(snapshot: Snapshot): string {
  return [
    `Moth Desktop ${snapshot.version} · ${snapshot.platform}`,
    ...snapshot.events.map(
      (row) =>
        `${new Date(row.at * 1000).toISOString()} ${row.level.toUpperCase()} [${row.category}] ${row.code}: ${description(row)}`,
    ),
  ].join("\n");
}
function options(labels: Labels): string {
  return (
    `<option value="all">${t("Все", "All")}</option>` +
    Object.entries(labels)
      .map(([key, label]) => `<option value="${key}">${t(...label)}</option>`)
      .join("")
  );
}

export function diagnosticsHtml(): string {
  return `<div class="page-heading"><div><p class="eyebrow">${t("СОСТОЯНИЕ", "STATUS")}</p><h1>${t("Диагностика", "Diagnostics")}</h1></div></div>
  <article class="settings-card log-card">
    <div class="log-heading">
      <h2>${t("Логи", "Logs")} <span class="muted" data-diagnostic-count></span></h2>
      <label><input type="checkbox" data-diagnostic-live checked> ${t("Автообновление", "Live refresh")}</label>
    </div>
    <p class="muted">${t("Последние 256 событий хранятся в памяти до выхода из Moth. Адреса серверов, ссылки и ключи в журнал не попадают.", "The latest 256 events stay in memory until you quit Moth. Server addresses, links and keys are not logged.")}</p>
    <div class="library-toolbar">
      <label>${t("Уровень", "Level")}<select data-diagnostic-level>${options(levels)}</select></label>
      <label>${t("Раздел", "Category")}<select data-diagnostic-category>${options(categories)}</select></label>
      <button class="button subtle" data-diagnostic-refresh>${t("Обновить", "Refresh")}</button>
    </div>
    <div class="data-table log-table" tabindex="0" role="region" aria-label="${t("Журнал событий", "Event log")}">
      <table><thead><tr><th>${t("Время", "Time")}</th><th>${t("Раздел", "Category")}</th><th>${t("Событие", "Event")}</th></tr></thead>
      <tbody data-diagnostic-rows></tbody></table>
    </div>
    <p class="dialog-error" role="alert" data-diagnostic-error></p>
    <div class="actions">
      <button class="button primary" data-diagnostic-preview disabled>${t("Предпросмотр экспорта", "Preview export")}</button>
      <button class="button subtle" data-diagnostic-clear disabled>${t("Очистить журнал", "Clear journal")}</button>
    </div>
    <dialog id="diagnostic-preview" aria-labelledby="diagnostic-title">
      <h2 id="diagnostic-title">${t("Экспорт выбранных событий", "Export filtered events")}</h2>
      <label class="library-toolbar">${t("Формат", "Format")}
        <select data-diagnostic-format><option value="json">JSON</option><option value="txt">TXT</option></select>
      </label>
      <pre class="diagnostic-preview" data-diagnostic-text translate="no"></pre>
      <div role="status" data-diagnostic-status></div>
      <div class="dialog-actions">
        <button class="button subtle" data-diagnostic-close>${t("Закрыть", "Close")}</button>
        <button class="button subtle" data-diagnostic-copy>${t("Скопировать", "Copy")}</button>
        <button class="button primary" data-diagnostic-download>${t("Скачать", "Download")}</button>
      </div>
    </dialog>
  </article>`;
}

let timer: number | undefined;
let level = "all";
let category = "all";
let live = true;
let format = "json";

export function bindDiagnostics(root: HTMLElement): void {
  window.clearInterval(timer);
  const rows = root.querySelector<HTMLTableSectionElement>(
    "[data-diagnostic-rows]",
  )!;
  if (!rows) return;
  const find = <T extends HTMLElement = HTMLElement>(name: string) =>
    root.querySelector<T>(`[data-diagnostic-${name}]`)!;
  const levelSelect = find<HTMLSelectElement>("level");
  const categorySelect = find<HTMLSelectElement>("category");
  const formatSelect = find<HTMLSelectElement>("format");
  const liveToggle = find<HTMLInputElement>("live");
  const refreshButton = find<HTMLButtonElement>("refresh");
  const clearButton = find<HTMLButtonElement>("clear");
  const previewButton = find<HTMLButtonElement>("preview");
  const error = find("error");
  const dialog = root.querySelector<HTMLDialogElement>("#diagnostic-preview")!;
  const preview = find("text");
  const status = find("status");
  const clock = new Intl.DateTimeFormat(currentLanguage(), {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
  let snapshot: Snapshot | null = null;
  let filtered: Snapshot | null = null;
  let pending = false;

  function draw() {
    const events = (snapshot?.events || []).filter(
      (row) =>
        (level === "all" || row.level === level) &&
        (category === "all" || row.category === category),
    );
    filtered = snapshot ? { ...snapshot, events } : null;
    const count = snapshot?.events.length || 0;
    find("count").textContent = `${events.length} / ${count}`;
    previewButton.disabled = !events.length;
    clearButton.disabled = !count;
    const empty = !count
      ? t("Журнал пуст", "No events")
      : t("Нет событий с этими фильтрами", "No matching events");
    rows.innerHTML =
      events
        .slice()
        .reverse()
        .map(
          (row) => `<tr>
      <td><time datetime="${new Date(row.at * 1000).toISOString()}">${clock.format(row.at * 1000)}</time>
      <span class="log-level log-${row.level}">${row.level}</span></td>
      <td>${t(...categories[row.category])}</td><td>${description(row)}</td>
    </tr>`,
        )
        .join("") || `<tr><td class="muted" colspan="3">${empty}</td></tr>`;
  }
  async function refresh(clear = false) {
    if (pending || dialog.open) return;
    pending = true;
    refreshButton.disabled = true;
    clearButton.disabled = true;
    if (clear) {
      previewButton.disabled = true;
      levelSelect.disabled = categorySelect.disabled = true;
    }
    try {
      if (!native) throw new Error();
      const next = sanitize(
        await invoke<Snapshot>(
          clear ? "clear_diagnostics" : "diagnostic_snapshot",
        ),
      );
      if (!rows.isConnected || dialog.open) return;
      error.textContent = "";
      if (clear || JSON.stringify(next) !== JSON.stringify(snapshot)) {
        snapshot = next;
        draw();
      }
    } catch {
      if (!rows.isConnected || dialog.open) return;
      snapshot = null;
      draw();
      error.textContent = !native
        ? t(
            "Журнал доступен в настольном приложении",
            "The log is available in the desktop app",
          )
        : clear
          ? t("Не удалось очистить журнал", "Could not clear the log")
          : t("Не удалось обновить журнал", "Could not refresh the log");
    } finally {
      pending = false;
      levelSelect.disabled = categorySelect.disabled = false;
      refreshButton.disabled = false;
      clearButton.disabled = !snapshot?.events.length;
    }
  }

  levelSelect.value = level;
  categorySelect.value = category;
  liveToggle.checked = live;
  formatSelect.value = format;
  levelSelect.onchange = () => {
    level = levelSelect.value;
    draw();
  };
  categorySelect.onchange = () => {
    category = categorySelect.value;
    draw();
  };
  liveToggle.onchange = () => {
    live = liveToggle.checked;
    if (live) void refresh();
  };
  refreshButton.onclick = () => void refresh();
  clearButton.onclick = () => void refresh(true);
  function showPreview() {
    status.textContent = "";
    if (filtered)
      preview.textContent =
        format === "txt"
          ? plainText(filtered)
          : JSON.stringify(filtered, null, 2);
  }
  previewButton.onclick = () => {
    if (!filtered?.events.length) return;
    showPreview();
    dialog.showModal();
  };
  formatSelect.onchange = () => {
    format = formatSelect.value;
    showPreview();
  };
  find("close").onclick = () => dialog.close();
  dialog.onclose = () => {
    preview.textContent = "";
    status.textContent = "";
  };
  find("copy").onclick = async () => {
    if (!preview.textContent) return;
    try {
      await navigator.clipboard.writeText(preview.textContent);
      status.textContent = t("Скопировано", "Copied");
    } catch {
      window.getSelection()?.selectAllChildren(preview);
      status.textContent = t(
        "Нажмите Ctrl+C, чтобы скопировать",
        "Press Ctrl+C to copy",
      );
    }
  };
  find("download").onclick = () => {
    if (!preview.textContent) return;
    const type =
      format === "json" ? "application/json" : "text/plain;charset=utf-8";
    const url = URL.createObjectURL(new Blob([preview.textContent], { type }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `Moth-diagnostics.${format}`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  void refresh();
  if (native)
    timer = window.setInterval(() => {
      if (
        live &&
        rows.isConnected &&
        document.visibilityState === "visible" &&
        document.hasFocus()
      )
        void refresh();
    }, 1500);
}
