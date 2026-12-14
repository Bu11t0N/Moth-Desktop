import { invoke } from "@tauri-apps/api/core";
import { native, type ConnectionSettings } from "./api";

export type ServerSort = "source" | "latency" | "name";
type Language = "legacy" | "system" | "ru" | "en";
export type LogLevel = "OFF" | "ERROR" | "WARN" | "INFO" | "DEBUG" | "VERBOSE";
type Theme = "legacy" | "system" | "light" | "dark";
const key = "moth.experience.v1";
const defaults = {
  language: "legacy" as Language,
  theme: "legacy" as Theme,
  amoled: false,
  largeTitles: true,
  titleHeight: 20,
  serverSort: "source" as ServerSort,
  detailedIcons: false,
  notifySpeed: true,
  notifyTotal: true,
  notifyUptime: false,
  logLevel: "INFO" as LogLevel,
  editServers: false,
  subscriptionHistory: false,
};
type Preferences = typeof defaults;
function decode(value: unknown): Preferences {
  const d = { ...defaults };
  if (!value || typeof value !== "object") return d;
  const p = value as Partial<Preferences>;
  for (const n of [
    "amoled",
    "largeTitles",
    "detailedIcons",
    "notifySpeed",
    "notifyTotal",
    "notifyUptime",
    "editServers",
    "subscriptionHistory",
  ] as const)
    if (typeof p[n] === "boolean") d[n] = p[n];
  if (
    p.logLevel &&
    ["OFF", "ERROR", "WARN", "INFO", "DEBUG", "VERBOSE"].includes(p.logLevel)
  )
    d.logLevel = p.logLevel;
  if (p.language && ["legacy", "system", "en", "ru"].includes(p.language))
    d.language = p.language;
  if (p.theme && ["legacy", "system", "light", "dark"].includes(p.theme))
    d.theme = p.theme;
  if (p.serverSort && ["source", "latency", "name"].includes(p.serverSort))
    d.serverSort = p.serverSort;
  if (typeof p.titleHeight === "number" && Number.isFinite(p.titleHeight))
    d.titleHeight = Math.min(30, Math.max(10, Math.round(p.titleHeight)));
  return d;
}
function load(): Preferences {
  try {
    return decode(JSON.parse(localStorage.getItem(key) || "null"));
  } catch {
    return { ...defaults };
  }
}
let prefs = load();
export const experiencePreferences = () => prefs;
export function saveExperience(delta: Partial<Preferences>) {
  const next = decode({ ...prefs, ...delta });
  localStorage.setItem(key, JSON.stringify(next));
  prefs = next;
}
export function localLanguage(legacy?: ConnectionSettings): "en" | "ru" {
  if (prefs.language === "legacy")
    return legacy?.language === "en" ? "en" : "ru";
  if (prefs.language !== "system") return prefs.language;
  return /^ru(?:-|$)/i.test(navigator.language) ? "ru" : "en";
}
const light = matchMedia("(prefers-color-scheme: light)");
const dark = (theme: string) =>
  theme === "dark" || (theme === "system" && !light.matches);
export function displayAppearance(legacy?: ConnectionSettings) {
  const theme =
    prefs.theme === "legacy" ? (legacy?.theme ?? "system") : prefs.theme;
  document.documentElement.dataset.theme =
    theme === "amoled" || (dark(theme) && prefs.amoled)
      ? "amoled"
      : dark(theme)
        ? "dark"
        : "light";
  document.documentElement.dataset.largeTitles = String(prefs.largeTitles);
  document.documentElement.style.setProperty(
    "--title-height",
    `${prefs.titleHeight}vh`,
  );
}
let traySettings = "";
export function syncTrayPreferences(legacy?: ConnectionSettings) {
  if (!native) return;
  const input = {
    english: localLanguage(legacy) === "en",
    speed: prefs.notifySpeed,
    total: prefs.notifyTotal,
    uptime: prefs.notifyUptime,
  };
  const id = JSON.stringify(input);
  if (traySettings === id) return;
  traySettings = id;
  void invoke("set_tray_preferences", { input }).catch(() => {
    if (traySettings === id) traySettings = "";
  });
}
export function watchSystemAppearance(
  getSettings: () => ConnectionSettings | undefined,
  redraw: () => void,
) {
  light.addEventListener("change", () => {
    displayAppearance(getSettings());
    const form = document.querySelector<HTMLFormElement>(
      "[data-experience-form]",
    );
    if (form) updateForm(form);
  });
  window.addEventListener("languagechange", () => {
    if (prefs.language !== "system") return;
    syncTrayPreferences(getSettings());
    redraw();
  });
}

function updateForm(form: HTMLFormElement) {
  const theme = form.elements.namedItem("theme") as HTMLSelectElement;
  form.querySelector<HTMLElement>("[data-amoled-option]")!.hidden = !dark(
    theme.value,
  );
  const title = form.elements.namedItem("largeTitles") as HTMLInputElement;
  form.querySelector<HTMLElement>("[data-title-option]")!.hidden =
    !title.checked;
  const height = form.elements.namedItem("titleHeight") as HTMLInputElement;
  form.querySelector<HTMLOutputElement>("[data-title-value]")!.value =
    `${height.value}%`;
}
export function experienceHtml(legacy?: ConnectionSettings) {
  const english = localLanguage(legacy) === "en";
  const t = (ru: string, en: string) => (english ? en : ru);
  const wantedTheme =
    prefs.theme === "legacy" ? (legacy?.theme ?? "system") : prefs.theme;
  const theme = wantedTheme === "amoled" ? "dark" : wantedTheme;
  const language =
    prefs.language === "legacy"
      ? (legacy?.language ?? "system")
      : prefs.language;
  const opts = (entries: [string, string][], value: string) =>
    entries
      .map(
        ([k, label]) =>
          `<option value="${k}" ${k === value ? "selected" : ""}>${label}</option>`,
      )
      .join("");
  const check = (
    name: keyof Preferences,
    label: string,
    checked = !!prefs[name],
  ) =>
    `<label><input type="checkbox" name="${name}" ${checked ? "checked" : ""}> ${label}</label>`;
  return `<article class="settings-card"><h2>${t("Интерфейс", "Appearance")}</h2><form class="network-form experience-form" data-experience-form>
    <div class="network-grid"><label>${t("Язык", "Language")}<select name="language">${opts(
      [
        ["system", t("Системный", "System")],
        ["en", "English"],
        ["ru", "Русский"],
      ],
      language,
    )}</select></label>
    <label>${t("Тема", "Theme")}<select name="theme">${opts(
      [
        ["system", t("Системная", "System")],
        ["light", t("Светлая", "Light")],
        ["dark", t("Тёмная", "Dark")],
      ],
      theme,
    )}</select></label></div>
    <div data-amoled-option>${check("amoled", t("Чёрный фон AMOLED", "AMOLED black"), prefs.amoled || wantedTheme === "amoled")}</div>
    ${check("largeTitles", t("Крупные заголовки", "Large page headings"))}
    <div data-title-option><label>${t("Дополнительная высота", "Heading height")} <output data-title-value></output><input name="titleHeight" type="range" min="10" max="30" value="${prefs.titleHeight}"></label>
    <button class="button subtle" type="button" data-reset-title>${t("Сбросить до 20%", "Reset to 20%")}</button></div>
    <label>${t("Сортировка серверов", "Server order")}<select name="serverSort">${opts(
      [
        ["source", t("По подписке", "Subscription order")],
        ["name", t("По названию", "Name")],
        ["latency", t("По задержке", "Latency")],
      ],
      prefs.serverSort,
    )}</select></label>
    ${check("detailedIcons", t("Значки с причинами ошибок проверки", "Probe failure icons"))}
    <h3>${t("Трей", "System tray")}</h3>
    ${check("notifySpeed", t("Скорость", "Speed"))}
    ${check("notifyTotal", t("Трафик за сеанс", "Session traffic"))}
    ${check("notifyUptime", t("Время подключения", "Connection time"))}
    <p class="muted">${t("Счётчики появляются только для вашего подключения и поддерживаемого ядра.", "Counters are shown only for your own connection and when supported by the engine.")}</p>
    <p role="status" data-experience-result></p>
    <div class="dialog-actions"><button class="button" type="submit">${t("Сохранить интерфейс", "Save appearance")}</button></div>
  </form></article>`;
}
export function bindExperience(
  root: HTMLElement,
  legacy: ConnectionSettings | undefined,
  redraw: () => void,
) {
  const form = root.querySelector<HTMLFormElement>("[data-experience-form]");
  if (!form) return;
  const field = (name: string) =>
    form.elements.namedItem(name) as HTMLInputElement;
  const update = () => updateForm(form);
  form.oninput = update;
  form.querySelector<HTMLButtonElement>("[data-reset-title]")!.onclick = () => {
    field("titleHeight").value = "20";
    update();
  };
  update();
  form.onsubmit = (event) => {
    event.preventDefault();
    try {
      saveExperience({
        language: field("language").value as Language,
        theme: field("theme").value as Theme,
        amoled: field("amoled").checked,
        largeTitles: field("largeTitles").checked,
        titleHeight: Number(field("titleHeight").value),
        serverSort: field("serverSort").value as ServerSort,
        detailedIcons: field("detailedIcons").checked,
        notifySpeed: field("notifySpeed").checked,
        notifyTotal: field("notifyTotal").checked,
        notifyUptime: field("notifyUptime").checked,
      });
    } catch {
      form.querySelector("[data-experience-result]")!.textContent =
        localLanguage(legacy) === "en"
          ? "Could not save interface preferences."
          : "Не удалось сохранить настройки интерфейса.";
      return;
    }
    syncTrayPreferences(legacy);
    redraw();
  };
}
