import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { native } from "./api";
import { currentLanguage, translate } from "./preferences";

type Status = {
  phase: string;
  update: { version: string; notes: string; file: string; size: number } | null;
  downloaded: number;
  total: number;
  error: string | null;
};
type Action =
  | "check_updates"
  | "download_update"
  | "install_update"
  | "restart_updated_app";
const initial: Status = {
  phase: "",
  update: null,
  downloaded: 0,
  total: 0,
  error: null,
};
let status = initial;
export let updateMonitor = false;
let root: HTMLElement;
let installed = "";
let onUpdatesPage = false;
let pending: Action | null = null;
let cancelling = false;
let installWhenReady = false;
let restarting = false;
const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const size = (bytes: number) =>
  `${(bytes / 1048576).toFixed(1)} ${t("МиБ", "MiB")}`;
const escape = (text: string) =>
  text.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
const messages: Record<string, string> = {
  "": "Проверьте, доступна ли новая версия.",
  checking: "Проверяем обновления…",
  current: "Новых подписанных обновлений нет.",
  available: "Доступна новая версия.",
  downloading: "Скачиваем и проверяем обновление…",
  ready: "Файл скачан, подпись проверена. Можно установить обновление.",
  authorizing: "Отключаем VPN и запрашиваем разрешение на установку…",
  verifying: "Updater повторно проверяет подпись, версию и файлы…",
  preparing: "Готовим установку…",
  installing: "Устанавливаем приложение, службу и сетевые компоненты…",
  rollingBack: "Установка не завершилась. Восстанавливаем предыдущую версию…",
  complete: "Обновление установлено. Открываем Moth…",
  failed:
    "Обновление не установлено. Предыдущая версия сохранена; можно повторить попытку.",
  recoveryFailed:
    "Автоматическое восстановление не подтверждено. Сохраните VPN отключённым и повторно установите полный пакет Moth.",
  error: "Не удалось завершить обновление.",
};

function buttons(): string {
  if (updateMonitor) {
    return ["complete", "failed"].includes(status.phase)
      ? `<button class="button" data-update="restart_updated_app">Открыть Moth</button>`
      : "";
  }
  if (status.phase === "checking" || status.phase === "downloading") {
    return `<button class="button subtle" data-update="cancel_update" ${cancelling ? "disabled" : ""}>${cancelling ? t("Отменяем…", "Cancelling…") : t("Отменить", "Cancel")}</button>`;
  }
  if (pending || status.phase === "authorizing") return "";
  const check = `<button class="button ${status.update ? "subtle" : ""}" data-update="check_updates" ${native ? "" : "disabled"}>Проверить обновления</button>`;
  if (!status.update || !native) return check;
  const ready = status.phase === "ready";
  const action = ready ? "install_update" : "download_update";
  const title = ready
    ? "Установить обновление"
    : onUpdatesPage
      ? t("Скачать и установить", "Download and install")
      : "Скачать обновление";
  const notice =
    ready || onUpdatesPage
      ? `<p class="muted">VPN будет отключён. Для установки потребуется разрешение администратора. Профили сохранятся.</p>`
      : "";
  return `${notice}<button class="button" data-update="${action}">${title}</button>${check}`;
}

function progressText() {
  const { downloaded, total } = status;
  return total
    ? `${Math.floor((downloaded * 100) / total)}% · ${size(downloaded)} / ${size(total)}`
    : "";
}

// Replace only the update card. Rebuilding the whole app for each progress
// event would discard pending edits to unrelated settings and steal focus.
function refresh() {
  const { phase, update, downloaded, total, error } = status;
  const marker = root?.querySelector<HTMLElement>("[data-update-marker]");
  if (marker) marker.hidden = !update;
  const panel = root?.querySelector<HTMLElement>("[data-updates]");
  if (!panel) return;
  const active = document.activeElement;
  const focused = active instanceof HTMLButtonElement && panel.contains(active);
  const title = updateMonitor
    ? "Установка обновления"
    : onUpdatesPage
      ? "Moth Desktop"
      : "Обновления";
  const message =
    phase === "cancelled"
      ? t("Отменено.", "Cancelled.")
      : (messages[phase] ?? "Проверяем состояние установки…");
  panel.innerHTML = `<article class="settings-card update-card">
    <h2>${title}</h2>
    ${!updateMonitor ? `<div class="setting"><span>${t("Установлено", "Installed")}</span><strong>${escape(installed)}</strong></div>` : ""}
    ${
      update
        ? `<div class="setting"><span>${updateMonitor ? t("Версия", "Version") : t("Доступно", "Available")}</span><strong>${escape(update.version)}</strong></div>
      ${update.size ? `<p class="muted update-package" translate="no">${escape(update.file)} · ${size(update.size)}</p>` : ""}
      ${update.notes ? `<p class="update-notes" translate="no">${escape(update.notes)}</p>` : ""}`
        : ""
    }
    <p role="status">${escape(message)}</p>
    ${phase === "downloading" ? `<progress ${total ? `max="${total}" value="${downloaded}"` : ""} aria-label="Скачивание обновления"></progress><p data-update-bytes>${progressText()}</p>` : ""}
    ${error ? `<p role="alert" class="dialog-error">${escape(translate(error))}</p>` : ""}
    ${buttons()}</article>`;
  panel
    .querySelectorAll<HTMLButtonElement>("[data-update]")
    .forEach((button) => {
      const action = button.dataset.update!;
      button.onclick = () =>
        action === "cancel_update" ? cancel() : run(action as Action);
    });
  if (focused)
    panel
      .querySelector<HTMLButtonElement>("button:not(:disabled)")
      ?.focus({ preventScroll: true });
}

function progress(next: Status) {
  // While a command is pending its return value is authoritative. Never let
  // a delayed progress event resurrect an already finished download.
  if (pending && next.phase !== status.phase) return;
  if (
    !pending &&
    !["checking", "downloading", "authorizing"].includes(status.phase)
  )
    return;
  status = next;
  const bar = root?.querySelector<HTMLProgressElement>(
    "[data-updates] progress",
  );
  if (bar && next.phase === "downloading" && next.total) {
    bar.max = next.total;
    bar.value = next.downloaded;
    root.querySelector("[data-update-bytes]")!.textContent = progressText();
  } else refresh();
}

export function bindUpdates(
  app: HTMLElement,
  version: string,
  selected = false,
) {
  root = app;
  installed = version;
  const opened = selected && !onUpdatesPage;
  onUpdatesPage = selected;
  if (!selected) installWhenReady = false;
  refresh();
  if (
    opened &&
    native &&
    !updateMonitor &&
    !pending &&
    !status.update &&
    ["", "current", "cancelled", "error"].includes(status.phase)
  )
    void run("check_updates");
}

async function cancel() {
  if (cancelling) return;
  installWhenReady = false;
  cancelling = true;
  refresh();
  try {
    await invoke("cancel_update");
  } catch {
    cancelling = false;
    status.error = t(
      "Не удалось отменить действие.",
      "Could not cancel this operation.",
    );
    refresh();
  }
}

async function run(action: Action) {
  if (!native || pending) return;
  pending = action;
  cancelling = false;
  try {
    if (action === "restart_updated_app") {
      await invoke(action);
      return;
    }
    if (action === "check_updates") {
      status = { ...initial, phase: "checking" };
      refresh();
      status = await invoke<Status>("check_updates");
      return;
    }
    if (action === "download_update") {
      installWhenReady = onUpdatesPage;
      status = {
        ...initial,
        update: status.update,
        phase: "downloading",
        total: status.update?.size ?? 0,
      };
      refresh();
      status = await invoke<Status>("download_update");
      if (!installWhenReady || cancelling || document.hidden) return;
    }
    if (status.phase !== "ready" || !status.update) return;
    pending = "install_update";
    status = { ...status, phase: "authorizing", error: null };
    refresh();
    await invoke("install_update");
  } catch (error) {
    const message =
      typeof error === "string" ? error : "Не удалось выполнить обновление";
    status = {
      ...status,
      phase: updateMonitor ? status.phase : "error",
      error: message,
    };
    if (pending === "install_update") {
      // If the user dismissed the OS prompt, the verified download can be
      // retried. Never assume that verification succeeded from UI state.
      const current = await invoke<Status>("update_status").catch(() => null);
      if (current?.phase === "ready" && current.update)
        status = { ...current, error: message };
    }
  } finally {
    pending = null;
    installWhenReady = false;
    cancelling = false;
    refresh();
  }
}

export async function startUpdater() {
  if (!native) return;
  updateMonitor =
    (await invoke<boolean>("update_monitor_mode").catch(() => false)) === true;
  if (!updateMonitor) {
    await listen<Status>("moth-update-progress", (event) =>
      progress(event.payload),
    ).catch(() => {});
    const current = await invoke<Status>("update_status").catch(() => null);
    if (current && typeof current.phase === "string") status = current;
    return;
  }
  const poll = async () => {
    try {
      status = await invoke<Status>("update_status");
      refresh();
      if (status.phase === "complete" && !restarting) {
        restarting = true;
        setTimeout(() => {
          void invoke("restart_updated_app").catch(() => {
            status.error =
              "Нажмите «Открыть Moth», чтобы запустить приложение.";
            refresh();
          });
        }, 800);
      }
    } catch {
      status.error =
        "Не удалось прочитать состояние установки. Установка может продолжаться; не запускайте её повторно.";
      refresh();
    }
  };
  await poll();
  let pending = false;
  setInterval(() => {
    if (pending) return;
    pending = true;
    void poll().finally(() => {
      pending = false;
    });
  }, 750);
}
