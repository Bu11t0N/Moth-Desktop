import type { Snapshot } from "./api";
import { icon, type Icon } from "./artwork";
import { autostartHtml } from "./autostart";
import { backupHtml } from "./backup";
import { experienceHtml } from "./experience";
import { guardHtml } from "./guard";
import { currentLanguage } from "./preferences";
import { providerSettings } from "./provider";
import { proxyHtml } from "./proxy";
import { networkSettingsHtml } from "./settings";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
type Entry = {
  id: string;
  glyph: Icon;
  title: string;
  detail: string;
  body: string;
};

export function settingsHtml(state: Snapshot) {
  const columns: { heading: string; entries: Entry[] }[] = [
    {
      heading: t("Подключение", "Connection"),
      entries: [
        {
          id: "mode",
          glyph: "power",
          title: t("Режим работы", "Mode"),
          detail: t("Туннель и локальный прокси", "Tunnel and local proxy"),
          body: proxyHtml(state),
        },
        {
          id: "network",
          glyph: "route",
          title: t("Сеть и маршруты", "Network and routing"),
          detail: t("DNS, проверки и приложения", "DNS, checks and apps"),
          body: networkSettingsHtml(state),
        },
        {
          id: "guard",
          glyph: "shield",
          title: "Kill switch",
          detail: t("Блокировка трафика вне VPN", "Block traffic outside VPN"),
          body: guardHtml(),
        },
        {
          id: "subscriptions",
          glyph: "subscription",
          title: t("Подписки", "Subscriptions"),
          detail: t(
            "Обновление и данные устройства",
            "Refresh and device details",
          ),
          body: providerSettings(state),
        },
      ],
    },
    {
      heading: t("Приложение", "Application"),
      entries: [
        {
          id: "appearance",
          glyph: "appearance",
          title: t("Оформление", "Appearance"),
          detail: t(
            "Тема, язык и значок в трее",
            "Theme, language and tray icon",
          ),
          body: experienceHtml(state.settings),
        },
        {
          id: "startup",
          glyph: "startup",
          title: t("Автозапуск", "Startup"),
          detail: t("Запуск при входе в систему", "Start when you sign in"),
          body: autostartHtml(),
        },
        {
          id: "backup",
          glyph: "backup",
          title: t("Резервные копии", "Backups"),
          detail: t(
            "Экспорт и перенос с Android",
            "Export and migrate from Android",
          ),
          body: backupHtml(),
        },
        {
          id: "updates",
          glyph: "updates",
          title: t("Обновления", "Updates"),
          detail: t("Проверить версию Moth", "Check your Moth version"),
          body: "<div data-updates></div>",
        },
      ],
    },
  ];

  const link = ({ id, glyph, title, detail }: Entry) =>
    `<button type="button" class="summary-card summary-row" data-settings-target="${id}" aria-controls="settings-${id}">
      <span class="glyph">${icon(glyph)}</span><span class="row-copy">
        <strong>${title}</strong><span class="row-meta">${detail}</span>
      </span>${icon("arrow")}
    </button>`;

  return `<div class="page-heading" id="settings-index" tabindex="-1"><h1>Настройки</h1></div>
    <div class="settings-directory">
      ${columns.map(({ heading, entries }) => `<div><h2>${heading}</h2>${entries.map(link).join("")}</div>`).join("")}
    </div>
    ${columns
      .flatMap(({ entries }) => entries)
      .map(
        ({
          id,
          body,
        }) => `<div class="settings-section" id="settings-${id}" tabindex="-1">
      <button class="back-to-index" data-settings-target="index" aria-label="${t("К списку настроек", "Back to settings list")}">${icon("up")}</button>
      ${body}
    </div>`,
      )
      .join("")}`;
}

export function bindSettingsIndex(root: HTMLElement) {
  for (const link of root.querySelectorAll<HTMLButtonElement>(
    "[data-settings-target]",
  )) {
    link.onclick = () => {
      const section = root.querySelector<HTMLElement>(
        "#settings-" + link.dataset.settingsTarget,
      );
      section?.focus({ preventScroll: true });
      section?.scrollIntoView({ block: "start" });
    };
  }
}
