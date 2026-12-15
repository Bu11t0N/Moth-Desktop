import type { Profile, Snapshot, TunnelState } from "./api";
import { icon, moth } from "./artwork";
import { currentLanguage } from "./preferences";
import { expiryDate } from "./provider";
import { lastProbe, profileTags } from "./serverList";
import { escapeHtml } from "./text";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);

function sessionStats(live: boolean) {
  const metrics = [
    ["speed", t("Скорость", "Speed")],
    ["total", t("За сеанс", "Session")],
    ["time", t("Подключено", "Uptime")],
  ] as const;
  return `<button type="button" class="summary-card session" data-go="activity" ${live ? "data-session-live" : ""}
    title="${t("Открыть статистику", "Open traffic statistics")}">
    ${metrics
      .map(
        ([key, label]) => `<span class="session-cell">
      <span class="metric-label">${icon(key)}${label}</span>
      <strong data-session-${key}>—</strong>
    </span>`,
      )
      .join("")}
  </button>`;
}

function sourceCard(state: Snapshot, selected?: Profile) {
  const sources = state.subscriptions || [];
  const source =
    selected && sources.find((s) => s.profiles.includes(selected.id));
  const expiration = expiryDate(source?.quota?.expires);
  const empty = !selected && !sources.length;
  const name = source
    ? source.name
    : empty
      ? t("Добавить подписку", "Add subscription")
      : selected
        ? t("Мои серверы", "My servers")
        : t("Подписки", "Subscriptions");
  let count = source?.profiles.length ?? state.profiles.length;
  if (selected && !source) {
    const excluded = new Set(state.archived);
    for (const s of sources)
      for (const profile of s.profiles) excluded.add(profile);
    count = state.profiles.filter((p) => !excluded.has(p.id)).length;
  }
  return `<button class="summary-card summary-row" data-subscription="${escapeHtml(source?.id || "")}" ${empty ? "data-source-add" : 'data-go="servers"'}>
    <span class="glyph">${icon(empty ? "plus" : "subscription")}</span>
    <span class="row-copy">
      <strong dir="auto" translate="no">${escapeHtml(name)}</strong>
      <span class="row-meta">${
        empty
          ? t("По ссылке провайдера", "From a provider link")
          : t("Серверов: ", "Servers: ") +
            count +
            (expiration ? " · " + t("до ", "until ") + expiration : "")
      }</span>
    </span>${icon("arrow")}
  </button>`;
}

function serverCard(state: Snapshot, selected?: Profile) {
  const last = selected && lastProbe(state, selected.id);
  return `<button class="summary-card summary-row server-choice" data-go="servers">
    <span class="glyph">${icon("node")}</span>
    <span class="row-copy">
      <strong class="selected-name" translate="no" dir="auto">${selected ? escapeHtml(selected.name) : t("Выбрать сервер", "Select server")}</strong>
      ${selected ? profileTags(selected) : `<span class="row-meta">${state.profiles.length ? t("Все серверы", "All servers") : t("Нет добавленных серверов", "No servers yet")}</span>`}
    </span>
    ${last ? `<span class="latency" data-latency="${last.tone}" title="${escapeHtml(last.description)}">${last.ms} ${t("мс", "ms")}</span>` : ""}
    ${icon("arrow")}
  </button>`;
}

type HomeProps = {
  state: Snapshot;
  selected?: Profile;
  vpn: TunnelState;
  connected: boolean;
  available: boolean;
  heading: string;
  message: string;
  protection: string;
  disabled: boolean;
  action: string;
};

export function homeHtml({
  state,
  selected,
  vpn,
  connected,
  available,
  heading,
  message,
  protection,
  disabled,
  action,
}: HomeProps) {
  const changing =
    vpn.phase === "connecting" ||
    vpn.phase === "disconnecting" ||
    (vpn.phase === "failed" && vpn.ownedByCaller);
  const pose = connected
    ? "online"
    : available && changing
      ? "pending"
      : "rest";
  const tunnel = vpn.mode !== "proxy";
  const detail =
    connected && tunnel && vpn.ownedByCaller
      ? t("Интернет через VPN доступен", "Internet access verified through VPN")
      : available &&
          tunnel &&
          vpn.phase === "disconnected" &&
          !selected &&
          !state.profiles.length
        ? t(
            "Для подключения добавьте сервер или подписку.",
            "Add a server or subscription to connect.",
          )
        : message;
  return `<div class="page-heading">
      <h1>${tunnel ? t("Подключение VPN", "VPN connection") : t("Подключение прокси", "Proxy connection")}</h1>
      <button class="button subtle" data-import>${icon("plus")} Добавить сервер</button>
    </div>
    <div class="overview">
      <article class="connection-card" data-state="${pose}">
        <div class="moth-stage">${moth}</div>
        <h2>${escapeHtml(heading)}</h2>
        <p class="card-description" role="status">${escapeHtml(detail)}</p>
        <button class="connect" ${disabled ? "disabled" : ""}>${icon("power")}${action}</button>
        <p class="protection-note">${icon("shield")}<span>${protection}</span></p>
        ${!available ? `<button class="text-link" data-go="diagnostics">${t("Проверить службу", "Check VPN service")}${icon("arrow")}</button>` : ""}
      </article>
      <div class="right-column">
        ${sessionStats(connected && vpn.ownedByCaller)}
        ${sourceCard(state, selected)}
        ${serverCard(state, selected)}
      </div>
    </div>`;
}
