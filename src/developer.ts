import { invoke } from "@tauri-apps/api/core";
import { native } from "./api";
import { currentLanguage } from "./preferences";
import {
  experiencePreferences,
  saveExperience,
  type LogLevel,
} from "./experience";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
export function developerHtml() {
  const prefs = experiencePreferences();
  return `<article class="settings-card"><h2>${t("Для разработчиков", "Developer options")}</h2>
    <div class="network-form">
    <label>${t("Записывать события уровня", "Capture log level")}
      <select data-log-capture ${native ? "" : "disabled"}>${[
        "OFF",
        "ERROR",
        "WARN",
        "INFO",
        "DEBUG",
        "VERBOSE",
      ]
        .map(
          (value) =>
            `<option value="${value}" ${prefs.logLevel === value ? "selected" : ""}>${value}</option>`,
        )
        .join("")}</select></label>
    <label><input type="checkbox" data-developer-edit ${prefs.editServers ? "checked" : ""}> ${t("Редактирование JSON в меню сервера", "JSON editor in server menu")}</label>
    <label><input type="checkbox" data-developer-changes ${prefs.subscriptionHistory ? "checked" : ""}> ${t("История в сведениях о подписке", "Change history in subscription details")}</label>
    <p role="status" data-developer-status></p></div></article>
    <article class="settings-card"><h2>${t("Журнал сбоев", "Crash log")}</h2>
    <p class="muted">${t("Хранится только время последней ошибки Rust в процессе клиента. Без стека, путей и данных подключения. Внезапное отключение питания и принудительное завершение не записываются.", "Only the time of the last Rust panic in the client process is kept, without a stack trace, paths or connection data. Power loss and forced termination are not recorded.")}</p>
    <pre class="diagnostic-preview" data-crash-text translate="no"></pre><p role="status" data-crash-status></p>
    <div class="actions"><button class="button subtle" data-crash-refresh ${native ? "" : "disabled"}>${t("Проверить журнал сбоев", "Refresh crash log")}</button>
    <button class="button subtle" data-crash-copy disabled>${t("Копировать запись сбоя", "Copy crash entry")}</button>
    <button class="button subtle" data-crash-download disabled>${t("Скачать запись сбоя", "Download crash entry")}</button>
    <button class="button subtle" data-crash-clear disabled>${t("Удалить запись сбоя", "Clear crash entry")}</button></div></article>`;
}
export function bindDeveloper(root: HTMLElement) {
  const level = root.querySelector<HTMLSelectElement>("[data-log-capture]");
  if (!level) return;
  const get = <T extends HTMLElement = HTMLElement>(name: string) =>
    root.querySelector<T>(`[data-${name}]`)!;
  const edit = get<HTMLInputElement>("developer-edit");
  const history = get<HTMLInputElement>("developer-changes");
  const message = get("developer-status");
  level.onchange = async () => {
    level.disabled = true;
    const value = level.value as LogLevel;
    try {
      await invoke("set_diagnostic_level", { level: value });
      saveExperience({ logLevel: value });
      message.textContent = "";
    } catch {
      const current = experiencePreferences().logLevel;
      level.value = current;
      void invoke("set_diagnostic_level", { level: current }).catch(() => {});
      message.textContent = t(
        "Не удалось сохранить уровень журнала",
        "Could not save the capture level",
      );
    } finally {
      level.disabled = false;
    }
  };
  edit.onchange = history.onchange = () => {
    try {
      saveExperience({
        editServers: edit.checked,
        subscriptionHistory: history.checked,
      });
      message.textContent = "";
    } catch {
      const p = experiencePreferences();
      edit.checked = p.editServers;
      history.checked = p.subscriptionHistory;
      message.textContent = t(
        "Не удалось сохранить настройки",
        "Could not save preferences",
      );
    }
  };
  const crash = get("crash-text");
  const status = get("crash-status");
  const copy = get<HTMLButtonElement>("crash-copy");
  const download = get<HTMLButtonElement>("crash-download");
  const clear = get<HTMLButtonElement>("crash-clear");
  const refresh = get<HTMLButtonElement>("crash-refresh");
  type Record = { at: number; version: string; platform: string };
  let text = "";
  let busy = false;
  async function load(clearIt = false) {
    if (busy) return;
    busy = true;
    refresh.disabled = true;
    copy.disabled = download.disabled = clear.disabled = true;
    text = "";
    crash.textContent = "";
    try {
      if (!native) throw new Error();
      if (clearIt) await invoke("clear_crash_record");
      const record = await invoke<Record | null>("crash_record");
      if (
        record &&
        Number.isSafeInteger(record.at) &&
        record.at > 0 &&
        record.at <= 4102444800 &&
        /^[0-9.]{1,20}$/.test(record.version) &&
        ["windows", "linux"].includes(record.platform)
      ) {
        text = `Moth Desktop (current build ${record.version}) · ${record.platform}\nRust panic · ${new Date(record.at * 1000).toISOString()}`;
        crash.textContent = text;
        status.textContent = "";
      } else {
        status.textContent = t("Записей нет", "No entries");
      }
    } catch {
      status.textContent = t(
        "Журнал сбоев недоступен",
        "Crash log unavailable",
      );
    } finally {
      busy = false;
      refresh.disabled = !native;
      copy.disabled = download.disabled = clear.disabled = !text;
    }
  }
  refresh.onclick = () => void load();
  clear.onclick = () => void load(true);
  copy.onclick = async () => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      status.textContent = t("Скопировано", "Copied");
    } catch {
      window.getSelection()?.selectAllChildren(crash);
    }
  };
  download.onclick = () => {
    if (!text) return;
    const url = URL.createObjectURL(
      new Blob([text], { type: "text/plain;charset=utf-8" }),
    );
    const a = document.createElement("a");
    a.href = url;
    a.download = "moth-crash.txt";
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  void load();
}
