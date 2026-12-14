import { invoke } from "@tauri-apps/api/core";
import { type Snapshot, native } from "./api";
import { currentLanguage } from "./preferences";
const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const e = (s: string) =>
  s.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
const source = "https://github.com/Bu11t0N/Moth-Desktop";
const cacheKey = "moth.release-notes.v1";
type Note = { version: string; body: string };
const cleanNotes = (raw: unknown): Note[] =>
  Array.isArray(raw)
    ? raw
        .slice(0, 10)
        .filter(
          (note): note is Note =>
            typeof note?.version === "string" &&
            /^[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}$/.test(note.version) &&
            typeof note.body === "string",
        )
        .map(({ version, body }) => ({ version, body: body.slice(0, 16384) }))
    : [];
function cachedNotes(): Note[] {
  try {
    const source = localStorage.getItem(cacheKey);
    return source && source.length <= 280000
      ? cleanNotes(JSON.parse(source))
      : [];
  } catch {
    return [];
  }
}
function link(page: "source" | "releases", title: string) {
  return native
    ? `<button class="button subtle" data-project-link="${page}">${title}</button>`
    : `<a class="button subtle" target="_blank" rel="noopener noreferrer" href="${source}${page === "releases" ? "/releases" : ""}">${title}</a>`;
}
export function aboutHtml(state: Snapshot): string {
  return `<div class="page-heading"><div><p class="eyebrow">MOTH DESKTOP</p><h1>${t("О приложении", "About")}</h1></div></div><article class="settings-card"><h2>Moth ${e(state.version)}</h2><p>GPL-3.0-or-later · ${e(state.capabilities.platform)}</p>
  <div class="setting"><span>${t("Защищённое хранилище", "Protected storage")}</span><strong>${state.capabilities.secureStorage ? (state.capabilities.platform === "linux" ? "Secret Service" : "Windows DPAPI") : t("Недоступно в этом режиме", "Unavailable in this mode")}</strong></div>
  <div class="actions">${link("source", t("Исходный код на GitHub", "Source code on GitHub"))}${link("releases", t("Релизы на GitHub", "GitHub releases"))}</div><p role="alert" data-about-error></p></article>
  <article class="settings-card"><h2>${t("Что нового", "What's new")}</h2><div class="actions"><button class="button subtle" data-release-refresh ${native ? "" : "disabled"}>${t("Обновить список с GitHub", "Refresh from GitHub")}</button></div>
  <p role="status" data-release-status></p><div data-release-notes></div>
  <details><summary>${t("Список изменений из установленной версии", "Bundled changelog")}</summary><pre class="diagnostic-preview" data-bundled-notes translate="no"></pre></details></article>
  <article class="settings-card"><h2>${t("Лицензии", "Licenses")}</h2>
  <div class="actions"><button class="button subtle" data-license="project">Moth · GPL-3.0</button>
    <button class="button subtle" data-license="singBox">sing-box · GPL-3.0</button>
    <button class="button subtle" data-license="xray">Xray · MPL-2.0</button>
    <button class="button subtle" data-license="rust">${t("Зависимости Rust", "Rust dependencies")}</button>
    <button class="button subtle" data-license="javaScript">Tauri API · jsQR</button>
    <button class="button subtle" data-license="thirdParty">${t("Пакеты, версии и условия", "Packages, versions and notices")}</button></div></article>
  <article class="settings-card"><h2>${t("Закреплённые ядра", "Pinned engines")}</h2>${state.engines.map((engine) => `<div class="setting"><span>${e(engine.name)} ${e(engine.version)}</span><strong>${engine.available ? t("Хэш проверен", "Hash verified") : t("Недоступно", "Unavailable")}</strong></div>`).join("")}</article>`;
}
export function bindAbout(root: HTMLElement): void {
  const section = root.querySelector<HTMLElement>("[data-release-notes]");
  if (!section) return;
  const error = root.querySelector<HTMLElement>("[data-about-error]")!;
  const status = root.querySelector<HTMLElement>("[data-release-status]")!;
  const refresh = root.querySelector<HTMLButtonElement>(
    "[data-release-refresh]",
  )!;
  const bundled = root.querySelector<HTMLPreElement>("[data-bundled-notes]")!;
  let notes = cachedNotes();
  function draw() {
    section!.replaceChildren();
    for (const note of notes) {
      const row = document.createElement("details");
      const summary = document.createElement("summary");
      summary.textContent = `Moth Desktop ${note.version}`;
      const body = document.createElement("pre");
      body.className = "diagnostic-preview";
      body.translate = false;
      body.textContent = note.body;
      row.append(summary, body);
      section!.append(row);
    }
  }
  draw();
  status.textContent = notes.length
    ? t("Сохранённая копия списка", "Saved copy of release notes")
    : t(
        "Онлайн-список не загружен",
        "Online release notes have not been loaded",
      );
  if (native) {
    void invoke<string>("bundled_changelog", {
      english: currentLanguage() === "en",
    })
      .then((text) => {
        if (typeof text === "string") bundled.textContent = text;
      })
      .catch(() => {});
  } else
    bundled.textContent = t(
      "Встроенный файл доступен в приложении.",
      "The bundled file is available in the app.",
    );
  refresh.onclick = async () => {
    refresh.disabled = true;
    status.textContent = t("Загрузка…", "Loading…");
    try {
      const next = cleanNotes(await invoke("release_history"));
      if (!next.length) throw new Error();
      notes = next;
      try {
        localStorage.setItem(cacheKey, JSON.stringify(next));
      } catch {}
      draw();
      status.textContent = t("Список обновлён", "Release notes refreshed");
    } catch {
      status.textContent = notes.length
        ? t(
            "GitHub недоступен. Показана сохранённая копия.",
            "GitHub unavailable. Showing the saved copy.",
          )
        : t(
            "GitHub недоступен. Откройте встроенный список или повторите попытку.",
            "GitHub unavailable. Open the bundled changelog or try again.",
          );
    } finally {
      refresh.disabled = false;
    }
  };
  root.querySelectorAll<HTMLButtonElement>("[data-project-link]").forEach(
    (button) =>
      (button.onclick = async () => {
        try {
          await invoke("open_project_page", {
            page: button.dataset.projectLink,
          });
        } catch {
          error.textContent = t(
            "Не удалось открыть браузер",
            "Could not open browser",
          );
        }
      }),
  );
  root.querySelectorAll<HTMLButtonElement>("[data-license]").forEach(
    (button) =>
      (button.onclick = async () => {
        try {
          if (!native) throw new Error();
          const doc = await invoke<{
            name: string;
            mime: string;
            text: string;
          }>("license_document", { kind: button.dataset.license });
          const url = URL.createObjectURL(
            new Blob([doc.text], { type: doc.mime }),
          );
          const link = document.createElement("a");
          link.href = url;
          link.download = doc.name;
          link.click();
          setTimeout(() => URL.revokeObjectURL(url), 1000);
        } catch {
          error.textContent = t(
            "Документы доступны в установленном приложении",
            "Documents are available in the installed application",
          );
        }
      }),
  );
}
