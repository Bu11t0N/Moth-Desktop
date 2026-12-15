import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { native } from "./api";
import { currentLanguage } from "./preferences";
type Connection = {
  token?: string;
  started?: string;
  rule?: string;
  network: string;
  destinationIp: string | null;
  host: string | null;
  port: number | null;
  process: string | null;
  uploadedBytes: number;
  downloadedBytes: number;
  via: string;
};
type Traffic = {
  session: string;
  elapsedSeconds: number;
  uploadedBytes: number;
  downloadedBytes: number;
  uploadPerSecond: number | null;
  downloadPerSecond: number | null;
  connectionsTotal: number;
  connections: Connection[];
};
type Counts = { upload: number; download: number };
type Daily = { day: number; bytes: Counts; apps: Record<string, Counts> };
type History = {
  trackApps?: boolean;
  daily?: Daily[];
  enabled: boolean;
  entries: {
    firstSeen: number;
    lastSeen: number;
    uploadedBytes: number;
    downloadedBytes: number;
  }[];
};
const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const e = (s: string) =>
  s.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
const bytes = (value: number | null) => {
  if (value === null) return "—";
  let unit = 0;
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toLocaleString(undefined, { maximumFractionDigits: unit ? 2 : 0 })} ${units[unit]}`;
};
let latest: Traffic | null = null;
let available = false;
let history: History = { enabled: false, entries: [] };
let historyAt = 0;
let root: HTMLElement | null = null;
let pending = false;
let windowFocused = true;
let nextAt = 0;
let dayRange: 7 | 30 = 7;
let appRange: 1 | 7 | 30 = 7;
let selectedDay: number | null = null;
let grouping = "app";
let ordering = "recent";
let rates = new Map<string, number>();
let lastSampleAt = 0;
let userClosed = new Set<string>();
let collapsed = new Set<string>();
let resourceAt = 0;
let resource: { cpuMs: number; uptimeMs: number } | null = null;
let load: number | null = null;
let points: { at: number; up: number; down: number }[] = [];
function chart(): string {
  if (points.length < 2)
    return `<p class="muted">${t("График появится после двух измерений скорости.", "The chart appears after two speed samples.")}</p>`;
  const from = points[0].at,
    to = points[points.length - 1].at,
    max = Math.max(1, ...points.flatMap((p) => [p.up, p.down]));
  const line = (key: "up" | "down") =>
    points
      .map(
        (p) =>
          `${10 + (580 * (p.at - from)) / Math.max(1, to - from)},${110 - (100 * p[key]) / max}`,
      )
      .join(" ");
  return `<svg class="traffic-chart" viewBox="0 0 600 125" role="img" aria-label="${t("Измеренные скорости загрузки и отдачи", "Measured download and upload speeds")}"><path d="M10 10v100h580" fill="none" stroke="currentColor" opacity=".3"/><polyline points="${line("down")}" fill="none" stroke="#77ad85" stroke-width="2"/><polyline points="${line("up")}" fill="none" stroke="#809ed2" stroke-width="2"/></svg><p class="muted">${t("Зелёный: загрузка · Синий: отдача · Последние 60 измерений", "Green: download · Blue: upload · Last 60 samples")} · max ${bytes(max)}/s</p>`;
}
function live(): string {
  if (!available || !latest)
    return `<p role="status">${t("Нет доступных счётчиков вашей активной сессии. Нужна служба 0.3.5 и поддерживаемое ядро.", "No counters are available for your active session. Service 0.3.5 and a supported engine are required.")}</p>`;
  const s = latest;
  const elapsed = elapsedTime(s.elapsedSeconds);
  return `<div class="traffic-metrics"><div><span>${t("Загрузка", "Download")}</span><strong>${bytes(s.downloadPerSecond)}/s</strong></div><div><span>${t("Отдача", "Upload")}</span><strong>${bytes(s.uploadPerSecond)}/s</strong></div><div><span>${t("Получено", "Received")}</span><strong>${bytes(s.downloadedBytes)}</strong></div><div><span>${t("Отправлено", "Sent")}</span><strong>${bytes(s.uploadedBytes)}</strong></div><div><span>${t("Время сессии ядра", "Engine session time")}</span><strong>${elapsed}</strong></div></div>${chart()}
  <h2>${t("Активные соединения", "Active connections")} · ${s.connectionsTotal}</h2><p class="muted">${t("Показаны до 128 соединений. Имена процессов и адреса отображаются только при наличии данных ядра; в историю они не сохраняются.", "Up to 128 connections are shown. Process names and destinations appear only when supplied by the engine; they are not saved in history.")}</p>
  ${flows(s)}`;
}

function observe(next: Traffic) {
  const now = Date.now();
  const elapsed = (now - lastSampleAt) / 1000;
  rates = new Map();
  if (latest?.session !== next.session) {
    recent = [];
    notice = "";
    userClosed.clear();
    collapsed.clear();
  } else if (
    available &&
    next.connectionsTotal === next.connections.length &&
    next.connections.every((c) => c.token)
  ) {
    const active = new Set(next.connections.map((c) => c.token));
    const seen = Date.now();
    const ended = latest.connections
      .filter((c) => c.token && !active.has(c.token))
      .map((c) => ({ ...c, seen, manual: userClosed.delete(c.token!) }));
    recent = [...ended, ...recent].slice(0, 32);
  }
  if (
    latest?.session === next.session &&
    elapsed > 0 &&
    elapsed <= 5 &&
    available
  ) {
    const before = new Map(latest.connections.map((row) => [row.token, row]));
    for (const row of next.connections) {
      const old = before.get(row.token);
      if (
        row.token &&
        old &&
        old.uploadedBytes <= row.uploadedBytes &&
        old.downloadedBytes <= row.downloadedBytes
      )
        rates.set(
          row.token,
          (row.uploadedBytes -
            old.uploadedBytes +
            (row.downloadedBytes - old.downloadedBytes)) /
            elapsed,
        );
    }
  }
  recent = recent.filter((row) => now - row.seen < 180000);
  lastSampleAt = now;
  latest = next;
}

type Ended = Connection & { seen: number; manual: boolean };
let recent: Ended[] = [];
let closing = false;
let notice = "";

function flows(s: Traffic) {
  const groups = new Map<string, Connection[]>();
  const opened = (value?: string) => (value ? Date.parse(value) || 0 : 0);
  const total = (row: Connection) => row.uploadedBytes + row.downloadedBytes;
  const rate = (row: Connection) =>
    row.token ? (rates.get(row.token) ?? -1) : -1;
  const sorted = [...s.connections].sort((a, b) =>
    ordering === "traffic"
      ? total(b) - total(a)
      : ordering === "speed"
        ? rate(b) - rate(a)
        : opened(b.started) - opened(a.started),
  );
  for (const row of sorted) {
    const key =
      grouping === "host"
        ? row.host || row.destinationIp || ""
        : grouping === "none"
          ? ""
          : row.process || "";
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)!.push(row);
  }
  const action = (rows: Connection[], label: string) => {
    const tokens = rows.map((c) => c.token);
    if (!tokens.length || tokens.length > 128 || !tokens.every(Boolean))
      return "";
    return `<button type="button" class="button subtle" data-close-flow="${e(tokens.join(","))}" ${closing ? "disabled" : ""}>${label}</button>`;
  };
  const time = (stamp?: string) =>
    stamp && Number.isFinite(Date.parse(stamp))
      ? e(new Date(stamp).toLocaleTimeString())
      : "—";
  const duration = (row: Connection, past: boolean) => {
    const start = opened(row.started);
    const end = past ? (row as Ended).seen : Date.now();
    if (!start || start > end) return "—";
    const seconds = Math.floor((end - start) / 1000);
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  };
  const table = (
    rows: Connection[],
    past = false,
  ) => `<div class="data-table"><table>
    <thead><tr>${[
      t("Назначение", "Destination"),
      t("Сеть", "Network"),
      t("Маршрут", "Route"),
      t("Открыто", "Opened"),
      t("Длительность", "Duration"),
      "↑",
      "↓",
      ...(past ? [] : [t("Скорость", "Speed")]),
      past ? t("Исчезло к", "Gone by") : t("Действие", "Action"),
    ]
      .map((x) => `<th scope="col">${x}</th>`)
      .join("")}</tr></thead>
    <tbody>${rows
      .map(
        (c) => `<tr>
      <td translate="no">${past ? e(c.process || "—") + " · " : ""}${e(c.host || c.destinationIp || "—")}${c.port == null ? "" : ":" + c.port}${c.host && c.destinationIp ? "<br>" + e(c.destinationIp) : ""}</td>
      <td>${e(c.network)}</td><td>${e(c.via)}${c.rule ? " · " + e(c.rule) : ""}</td><td>${time(c.started)}</td><td>${duration(c, past)}</td>
      <td>${bytes(c.uploadedBytes)}</td><td>${bytes(c.downloadedBytes)}</td>
      ${past ? "" : `<td>${rate(c) < 0 ? "—" : bytes(rate(c)) + "/s"}</td>`}
      <td>${past ? e(new Date((c as Ended).seen).toLocaleTimeString()) + ((c as Ended).manual ? " · " + t("Закрыто вручную", "Closed manually") : "") : action([c], t("Закрыть", "Close"))}</td>
    </tr>`,
      )
      .join("")}</tbody></table></div>`;
  return `<p role="status">${e(notice)}</p>
    ${s.connectionsTotal === sorted.length && sorted.length > 1 ? action(sorted, t("Закрыть все соединения", "Close all connections")) : ""}
    ${
      Array.from(groups, ([name, rows]) => {
        const group = `${grouping}:${name}`;
        const label =
          name ||
          (grouping === "none"
            ? t("Все соединения", "All connections")
            : grouping === "host"
              ? t("Хост неизвестен", "Unknown host")
              : t("Процесс неизвестен", "Unknown process"));
        return `<details class="flow-group" data-flow-group="${e(group)}" ${collapsed.has(group) ? "" : "open"}>
        <summary><strong translate="no">${e(label)}</strong> · ${rows.length}
        <span>↑ ${bytes(rows.reduce((sum, c) => sum + c.uploadedBytes, 0))} · ↓ ${bytes(rows.reduce((sum, c) => sum + c.downloadedBytes, 0))}</span></summary>
        ${name && rows.length > 1 && (rows.length !== sorted.length || s.connectionsTotal !== sorted.length) ? action(rows, t("Закрыть показанные", "Close shown")) : ""}
        ${table(rows)}</details>`;
      }).join("") || t("Нет активных соединений", "No active connections")
    }
    ${recent.length ? `<section data-recent-flows><h2>${t("Недавно завершённые", "Recently ended")}</h2><p class="muted">${t("Время первого полного замера без соединения, объём на момент последнего наблюдения. Хранится только в памяти текущей сессии.", "Time of the first full sample without the connection, with last observed totals. Kept only in memory for this session.")}</p>${table(recent, true)}</section>` : ""}`;
}

async function closeFlows(tokens: string[]) {
  if (closing || !latest || !available || !tokens.length || tokens.length > 128)
    return;
  const session = latest.session;
  if (
    !confirm(
      t(
        "Прервать выбранные соединения?",
        "Interrupt the selected connections?",
      ) +
        " (" +
        tokens.length +
        ")",
    )
  )
    return;
  if (session !== latest?.session || !available) return;
  closing = true;
  try {
    let count = 0;
    for (let i = 0; i < tokens.length; i += 32) {
      if (session !== latest?.session || !available) throw new Error();
      const batch = tokens.slice(i, i + 32);
      const n = await invoke<number>("close_flows", { session, tokens: batch });
      if (!Number.isInteger(n) || n < 0 || n > batch.length) throw new Error();
      count += n;
      if (n === batch.length && session === latest?.session) {
        for (const token of batch) userClosed.add(token);
        while (userClosed.size > 128)
          userClosed.delete(userClosed.values().next().value!);
      }
    }
    if (session === latest?.session)
      notice =
        t("Подтверждено закрытий", "Confirmed closures") +
        " " +
        count +
        " / " +
        tokens.length;
  } catch {
    if (session === latest?.session)
      notice = t(
        "Не удалось подтвердить закрытие. Обновите список.",
        "Could not confirm closure. Refresh the list.",
      );
  } finally {
    closing = false;
    nextAt = 0;
  }
}
function historyRows(): string {
  return (
    dailyHistory() +
    `<div class="data-table"><table><thead><tr><th>${t("Последнее измерение", "Last observation")}</th><th>${t("Отправлено", "Sent")}</th><th>${t("Получено", "Received")}</th></tr></thead><tbody>${
      history.entries
        .slice()
        .reverse()
        .map(
          (row) =>
            `<tr><td>${e(new Date(row.lastSeen * 1000).toLocaleString())}</td><td>${bytes(row.uploadedBytes)}</td><td>${bytes(row.downloadedBytes)}</td></tr>`,
        )
        .join("") ||
      `<tr><td colspan="3">${t("Сохранённых измерений нет", "No saved observations")}</td></tr>`
    }</tbody></table></div>`
  );
}
const utcDay = () => Math.floor(Date.now() / 86400000);
const add = (a: Counts, b: Counts): Counts => ({
  upload: a.upload + b.upload,
  download: a.download + b.download,
});
const zero = { upload: 0, download: 0 };
const totals = (days: Daily[]) => days.map((d) => d.bytes).reduce(add, zero);
const usage = (d?: Counts) =>
  d ? `↓ ${bytes(d.download)} · ↑ ${bytes(d.upload)}` : "—";
function dailyHistory() {
  const today = utcDay();
  const all = (history.daily || []).filter(
    (d) => Number.isSafeInteger(d.day) && d.day <= today && d.day >= today - 89,
  );
  const days = (n: number) => all.filter((d) => d.day > today - n);
  const range = [
    [1, t("Сегодня", "Today")],
    [7, t("7 дней", "7 days")],
    [30, t("30 дней", "30 days")],
  ] as const;
  const cards = range
    .map(([n, label]) => {
      const rows = days(n);
      return `<div><span>${label}</span><strong>${usage(rows.length ? totals(rows) : undefined)}</strong></div>`;
    })
    .join("");
  const formatDay = (day: number) =>
    e(
      new Date(day * 86400000).toLocaleDateString(currentLanguage(), {
        day: "numeric",
        month: "short",
        timeZone: "UTC",
      }),
    );
  const shown = days(dayRange);
  const max = Math.max(
    1,
    ...shown.flatMap((row) => [row.bytes.download, row.bytes.upload]),
  );
  const chart = Array.from(
    { length: dayRange },
    (_, i) => today - dayRange + i + 1,
  )
    .map((day) => {
      const row = shown.find((d) => d.day === day);
      return `<button class="button subtle" type="button" data-usage-day="${day}" aria-pressed="${day === selectedDay}" aria-label="${formatDay(day)} UTC: ${usage(row?.bytes)}">
      ${row ? `<meter class="day-down" max="${max}" value="${row.bytes.download}"></meter><meter class="day-up" max="${max}" value="${row.bytes.upload}"></meter>` : "—"}
      <small>${formatDay(day)}</small></button>`;
    })
    .join("");
  const sample = shown.find((d) => d.day === selectedDay);
  const applications = new Map<string, Counts>();
  const chosen = days(appRange);
  for (const row of chosen)
    for (const [name, data] of Object.entries(row.apps || {}))
      applications.set(name, add(applications.get(name) || zero, data));
  const measured = [...applications].sort(
    (a, b) => b[1].upload + b[1].download - a[1].upload - a[1].download,
  );
  const attributable = measured.map(([, counts]) => counts).reduce(add, zero);
  const overall = totals(chosen);
  const unassigned = {
    upload: Math.max(0, overall.upload - attributable.upload),
    download: Math.max(0, overall.download - attributable.download),
  };
  return `<div class="traffic-metrics" data-daily-totals>${cards}</div>
    <div class="actions"><label>${t("График", "Chart")} <select data-usage-range>
      ${range
        .slice(1)
        .map(
          ([v, label]) =>
            `<option value="${v}" ${v === dayRange ? "selected" : ""}>${label}</option>`,
        )
        .join("")}</select></label></div>
    <div class="usage-chart">${chart}</div>
    <p role="status" data-usage-day-result>${selectedDay !== null ? formatDay(selectedDay) + " UTC: " + usage(sample?.bytes) : t("Выберите день. Даты по UTC.", "Select a day. Dates use UTC.")}</p>
    <h3>${t("Трафик приложений", "App traffic")}</h3>
    <label>${t("Период", "Period")} <select data-app-range>${range.map(([v, label]) => `<option value="${v}" ${v === appRange ? "selected" : ""}>${label}</option>`).join("")}</select></label>
    <p class="muted">${t("Показаны только измеренные изменения потоков между замерами. Напрямую вне Moth данные не учитываются.", "Only measured flow deltas between observations are shown. Traffic entirely outside Moth is excluded.")}</p>
    <div class="data-table" data-app-usage><table><tbody>${measured.map(([name, counts]) => `<tr><th scope="row" translate="no">${e(name)}</th><td>${usage(counts)}</td></tr>`).join("")}
    ${chosen.length ? `<tr><th scope="row">${t("Не отнесено к приложению", "Not attributed to an application")}</th><td>${usage(unassigned)}</td></tr>` : `<tr><td>${t("Нет измерений за период", "No observations in this period")}</td></tr>`}</tbody></table></div>`;
}
function resourceView() {
  if (!resource)
    return t("Данные процессора недоступны", "CPU data unavailable");
  return `${t("Время CPU", "CPU time")}: ${(resource.cpuMs / 1000).toFixed(2)} s ·
    ${t("Нагрузка клиента (100% = одно ядро)", "Client load (100% = one core)")}: ${load === null ? "—" : load.toFixed(1) + "%"}`;
}
export function trafficHtml(): string {
  return `<div class="page-heading"><div><p class="eyebrow">${t("ИЗМЕРЕНИЯ", "MEASUREMENTS")}</p><h1>${t("Статистика и соединения", "Traffic and connections")}</h1><p class="muted">${t("Реальные счётчики ядра. Данные обновляются, пока это окно активно.", "Actual engine counters. Data updates while this window is active.")}</p></div></div>
  <article class="settings-card"><h2>${t("Ресурсы", "Resources")}</h2><p data-resource-view>${resourceView()}</p><p class="muted">${t("Только процесс клиента, без ядра VPN, службы и расхода батареи.", "Client process only, excluding VPN engine, service and battery estimates.")}</p></article>
  <article class="settings-card"><div class="library-toolbar">
    <label>${t("Группировка", "Group by")} <select data-flow-grouping>
      ${[
        ["app", t("Приложение", "App")],
        ["host", t("Хост", "Host")],
        ["none", t("Без группировки", "No grouping")],
      ]
        .map(
          ([v, l]) =>
            `<option value="${v}" ${v === grouping ? "selected" : ""}>${l}</option>`,
        )
        .join("")}</select></label>
    <label>${t("Порядок", "Order")} <select data-flow-order>
      ${[
        ["recent", t("Новые", "Newest")],
        ["speed", t("Скорость", "Speed")],
        ["traffic", t("Трафик", "Traffic")],
      ]
        .map(
          ([v, l]) =>
            `<option value="${v}" ${v === ordering ? "selected" : ""}>${l}</option>`,
        )
        .join("")}</select></label></div>
    <div data-traffic-view>${live()}</div></article><article class="settings-card"><h2>${t("История расхода", "Traffic history")}</h2>
  <label><input type="checkbox" data-history-enable ${history.enabled ? "checked" : ""}> ${t("Сохранять измерения расхода", "Save traffic observations")}</label>
  <label><input type="checkbox" data-history-apps ${history.trackApps ? "checked" : ""} ${!history.enabled ? "disabled" : ""}> ${t("Сохранять имена приложений и их объёмы", "Save app names and byte counts")}</label>
  <p class="muted">${t("Измерения сохраняются в защищённом хранилище за 90 дней, не чаще раза в 30 секунд на открытой вкладке статистики. Адреса и пути не сохраняются. История не входит в копию.", "Measurements are kept in protected storage for 90 days, sampled at most every 30 seconds on the open Traffic page. No addresses or paths are stored. History is excluded from backups.")}</p>
  <div data-history-rows>${historyRows()}</div><button class="button subtle" data-history-clear>${t("Очистить историю…", "Clear history…")}</button><p role="alert" data-history-error></p>
  <dialog id="history-clear"><h2>${t("Удалить сохранённые измерения?", "Delete saved observations?")}</h2><p>${t("Новые записи начнутся после следующего измерения. Подключение и профили не меняются.", "New records start after the next observation. The connection and profiles are unchanged.")}</p><div class="dialog-actions"><button class="button subtle" data-history-cancel>${t("Отмена", "Cancel")}</button><button class="button primary" data-history-confirm>${t("Очистить", "Clear")}</button></div></dialog></article>`;
}
export function bindTraffic(element: HTMLElement): void {
  root = element;
  if (element.querySelector("[data-session-live]")) {
    nextAt = 0;
    void poll();
    return;
  }
  const check = element.querySelector<HTMLInputElement>(
    "[data-history-enable]",
  );
  if (!check) return;
  const appCheck = element.querySelector<HTMLInputElement>(
    "[data-history-apps]",
  )!;
  const liveView = element.querySelector<HTMLElement>("[data-traffic-view]")!;
  const repaint = () => {
    liveView.innerHTML = live();
  };
  liveView.addEventListener(
    "toggle",
    (event) => {
      const group = event.target as HTMLDetailsElement;
      if (group.dataset.flowGroup === undefined) return;
      if (group.open) collapsed.delete(group.dataset.flowGroup);
      else collapsed.add(group.dataset.flowGroup);
    },
    true,
  );
  element.querySelector<HTMLSelectElement>("[data-flow-grouping]")!.onchange = (
    event,
  ) => {
    grouping = (event.target as HTMLSelectElement).value;
    repaint();
  };
  element.querySelector<HTMLSelectElement>("[data-flow-order]")!.onchange = (
    event,
  ) => {
    ordering = (event.target as HTMLSelectElement).value;
    repaint();
  };
  const historyView = element.querySelector<HTMLElement>(
    "[data-history-rows]",
  )!;
  historyView.onclick = (event) => {
    const day = (event.target as Element).closest<HTMLElement>(
      "[data-usage-day]",
    );
    if (day) {
      selectedDay = Number(day.dataset.usageDay);
      historyView.innerHTML = historyRows();
      historyView
        .querySelector<HTMLElement>(`[data-usage-day="${selectedDay}"]`)
        ?.focus({ preventScroll: true });
    }
  };
  historyView.onchange = (event) => {
    const input = event.target as HTMLSelectElement;
    if (input.matches("[data-usage-range]")) {
      dayRange = input.value === "30" ? 30 : 7;
      selectedDay = null;
    } else if (input.matches("[data-app-range]")) {
      appRange = input.value === "1" ? 1 : input.value === "30" ? 30 : 7;
    } else return;
    historyView.innerHTML = historyRows();
    const selector = input.matches("[data-usage-range]")
      ? "[data-usage-range]"
      : "[data-app-range]";
    historyView
      .querySelector<HTMLElement>(selector)
      ?.focus({ preventScroll: true });
  };
  liveView.onclick = (event) => {
    const tokens = (event.target as Element).closest<HTMLElement>(
      "[data-close-flow]",
    )?.dataset.closeFlow;
    if (tokens) void closeFlows(tokens.split(","));
  };
  const dialog = element.querySelector<HTMLDialogElement>("#history-clear")!;
  const change = async (clear: boolean) => {
    try {
      history = await invoke<History>("set_traffic_history", {
        enabled: check.checked,
        trackApps: appCheck.checked,
        clear,
      });
      historyAt = Date.now();
      appCheck.disabled = !history.enabled;
      appCheck.checked = !!history.trackApps;
      historyView.innerHTML = historyRows();
      dialog.close();
    } catch {
      check.checked = history.enabled;
      appCheck.checked = !!history.trackApps;
      appCheck.disabled = !history.enabled;
      element.querySelector("[data-history-error]")!.textContent = t(
        "Не удалось изменить историю в защищённом хранилище",
        "Could not change history in protected storage",
      );
    }
  };
  check.onchange = appCheck.onchange = () => void change(false);
  element.querySelector<HTMLButtonElement>("[data-history-clear]")!.onclick =
    () => dialog.showModal();
  element.querySelector<HTMLButtonElement>("[data-history-cancel]")!.onclick =
    () => dialog.close();
  element.querySelector<HTMLButtonElement>("[data-history-confirm]")!.onclick =
    () => void change(true);
  nextAt = 0;
  historyAt = 0;
}
type SessionSummary = {
  bytesPerSecond: number | null;
  totalBytes: number;
  elapsedSeconds: number;
};
function elapsedTime(seconds: number) {
  return `${Math.floor(seconds / 3600)}:${String(Math.floor((seconds % 3600) / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`;
}

async function updateHome(view: HTMLElement) {
  const summary = await invoke<SessionSummary | null>("session_summary").catch(
    () => null,
  );
  // A different page, connection, or owner may have replaced this view meanwhile.
  if (!view.isConnected) return;
  const valid = (n: unknown): n is number =>
    typeof n === "number" && Number.isSafeInteger(n) && n >= 0;
  const display = (target: string, value: string) => {
    const node = view.querySelector(target);
    if (node && node.textContent !== value) node.textContent = value;
  };
  display(
    "[data-session-speed]",
    valid(summary?.bytesPerSecond)
      ? bytes(summary.bytesPerSecond) + t("/с", "/s")
      : "—",
  );
  display(
    "[data-session-total]",
    valid(summary?.totalBytes) ? bytes(summary.totalBytes) : "—",
  );
  display(
    "[data-session-time]",
    valid(summary?.elapsedSeconds) ? elapsedTime(summary.elapsedSeconds) : "—",
  );
}

async function poll(): Promise<void> {
  const home = root?.querySelector<HTMLElement>("[data-session-live]");
  if (
    !native ||
    (!home && !root?.querySelector("[data-traffic-view]")) ||
    document.visibilityState !== "visible" ||
    !windowFocused ||
    pending ||
    Date.now() < nextAt
  )
    return;
  pending = true;
  nextAt = Date.now() + 1000;
  if (home) {
    try {
      await updateHome(home);
    } finally {
      pending = false;
    }
    return;
  }
  if (Date.now() - resourceAt > 4000) {
    resourceAt = Date.now();
    void invoke<NonNullable<typeof resource>>("resource_snapshot")
      .then((next) => {
        if (!Number.isFinite(next?.cpuMs) || !Number.isFinite(next?.uptimeMs))
          throw new Error();
        const baseline = resource;
        resource = next;
        load =
          baseline &&
          next.uptimeMs > baseline.uptimeMs &&
          next.cpuMs >= baseline.cpuMs
            ? (100 * (next.cpuMs - baseline.cpuMs)) /
              (next.uptimeMs - baseline.uptimeMs)
            : null;
      })
      .catch(() => {
        resource = load = null;
      })
      .finally(() => {
        const view = root?.querySelector("[data-resource-view]");
        if (view) view.textContent = resourceView();
      });
  }
  try {
    const next = await invoke<Traffic>("traffic_snapshot");
    if (
      !next ||
      !Array.isArray(next.connections) ||
      typeof next.uploadedBytes !== "number"
    )
      throw new Error();
    if (
      latest?.session !== next.session ||
      (points.length && Date.now() - points[points.length - 1].at > 5000)
    )
      points = [];
    observe(next);
    available = true;
    if (next.downloadPerSecond !== null && next.uploadPerSecond !== null) {
      points.push({
        at: Date.now(),
        up: next.uploadPerSecond,
        down: next.downloadPerSecond,
      });
      points = points.slice(-60);
    }
  } catch {
    available = false;
  }
  try {
    if (Date.now() - historyAt > 30000) {
      const next = await invoke<History>("traffic_history");
      if (Array.isArray(next?.entries)) {
        history = next;
        historyAt = Date.now();
        const check = root?.querySelector<HTMLInputElement>(
          "[data-history-enable]",
        );
        if (check) check.checked = history.enabled;
        const apps = root?.querySelector<HTMLInputElement>(
          "[data-history-apps]",
        );
        if (apps) {
          apps.checked = !!history.trackApps;
          apps.disabled = !history.enabled;
        }
        const rows = root?.querySelector("[data-history-rows]");
        if (rows) rows.innerHTML = historyRows();
      }
    }
  } catch {
    /* Live measurements remain usable if protected history is unavailable. */
  }
  const view = root?.querySelector("[data-traffic-view]");
  if (view) {
    const focus = view.contains(document.activeElement)
      ? (document.activeElement as HTMLElement)?.dataset.closeFlow
      : undefined;
    view.innerHTML = live();
    if (focus)
      Array.from(view.querySelectorAll<HTMLElement>("[data-close-flow]"))
        .find((el) => el.dataset.closeFlow === focus)
        ?.focus({ preventScroll: true });
  }
  pending = false;
}
setInterval(() => void poll(), 500);
if (native) {
  try {
    void getCurrentWindow()
      .onFocusChanged((event) => {
        windowFocused = event.payload;
        if (windowFocused) nextAt = 0;
      })
      .catch(() => {});
  } catch {
    /* Browser-only adapters have no native window metadata. */
  }
}
