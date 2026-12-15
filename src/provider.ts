import { experiencePreferences } from "./experience";
import { invoke } from "@tauri-apps/api/core";
import {
  call,
  deviceId,
  type Snapshot,
  type Subscription,
  type SubscriptionDevice,
} from "./api";
import { currentLanguage } from "./preferences";
import "./provider.css";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const esc = (s: string) =>
  s.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
const field = (form: HTMLFormElement, name: string) =>
  form.elements.namedItem(name) as HTMLInputElement;
const btn = (root: HTMLElement, key: string) =>
  root.querySelector<HTMLButtonElement>(`[data-${key}]`)!;
const mask = "••••••••••";
const deviceKeys = ["os", "osVersion", "model"] as const;
const deviceHeaders = ["x-device-os", "x-ver-os", "x-device-model"];
const refreshHours = [0, 1, 2, 3, 6, 12, 24] as const;
const activeAgent = (value: string, version: string) =>
  !value || value === "Moth" ? `Moth/${version}` : value;

export function refreshOptions(selected = 0) {
  const labels = [
    t("Вручную", "Manual"),
    t("Каждый час", "Every hour"),
    t("Каждые 2 часа", "Every 2 hours"),
    t("Каждые 3 часа", "Every 3 hours"),
    t("Каждые 6 часов", "Every 6 hours"),
    t("Каждые 12 часов", "Every 12 hours"),
    t("Раз в сутки", "Once a day"),
  ];
  return refreshHours
    .map((n, i) => `<option value="${n}" ${n === selected ? "selected" : ""}>${labels[i]}</option>`)
    .join("");
}

// Moth Android 1.0.4 UserAgents.kt. Happ and Mihomo have no versioned
// presets in that file. Keep their optional product tokens unversioned.
function presets(global: boolean) {
  return [
    ...(!global
      ? [["inherit", t("Общая настройка", "Use global setting"), ""]]
      : []),
    ["moth", "Moth", global ? "" : "Moth"],
    ["v2rayng", "v2rayNG", "v2rayNG/2.3.11"],
    [
      "hiddify",
      "Hiddify",
      "HiddifyNext/4.1.1 (android) like ClashMeta v2ray sing-box",
    ],
    ["singbox", "sing-box", "SFA (sing-box 1.14.3; language en_US)"],
    ["incy", "INCY", "INCY/3.7.9/android"],
    ["happ", "Happ", "Happ"],
    ["mihomo", "Clash / Mihomo", "mihomo"],
  ];
}
export function agentFields() {
  return `<label>User-Agent<select name="agentPreset"></select></label>
    <div data-custom-agent hidden><label>${t("Своё значение", "Custom value")}<input name="userAgent" maxlength="160" autocomplete="off" spellcheck="false" pattern="[ -~]{1,160}"></label></div>`;
}
function bindAgent(
  form: HTMLFormElement,
  value: string,
  global: boolean,
  update: () => void,
) {
  const agent = field(form, "userAgent");
  const preset = form.querySelector<HTMLSelectElement>("[name=agentPreset]")!;
  const choices = presets(global);
  if (global && value === "Moth") value = "";
  preset.replaceChildren(
    ...choices.map(([id, name]) => new Option(name, id)),
    new Option(t("Свой User-Agent", "Custom User-Agent"), "custom"),
  );
  preset.value =
    choices.find(([, , standard]) => standard === value)?.[0] ?? "custom";
  agent.value = value;
  const change = () => {
    const custom = preset.value === "custom";
    form.querySelector<HTMLElement>("[data-custom-agent]")!.hidden = !custom;
    agent.required = custom;
    if (!custom) agent.value = choices.find(([id]) => id === preset.value)![2];
    agent.setCustomValidity(
      custom && !agent.value.trim()
        ? t("Укажите User-Agent", "Enter a User-Agent")
        : "",
    );
    update();
  };
  preset.onchange = change;
  agent.oninput = change;
  change();
}
function deviceValues(
  state: Snapshot,
  form?: HTMLFormElement,
): SubscriptionDevice {
  const prefs = state.providerPreferences;
  const get = (key: (typeof deviceKeys)[number]) =>
    (form ? field(form, key).value.trim() : prefs?.device[key]?.trim()) ||
    prefs?.defaults[key] ||
    "—";
  return { os: get("os"), osVersion: get("osVersion"), model: get("model") };
}
function preview(
  form: HTMLFormElement,
  ua: string,
  hwid: boolean,
  info: boolean,
  device: SubscriptionDevice,
) {
  const lines = [`User-Agent: ${ua}`];
  if (hwid) {
    lines.push(`x-hwid: ${mask}`);
    if (info)
      deviceKeys.forEach((key, i) =>
        lines.push(`${deviceHeaders[i]}: ${device[key]}`),
      );
  } else {
    lines.push(
      t("Данные устройства не отправляются", "Device data is not sent"),
    );
  }
  form.querySelector("pre")!.textContent = lines.join("\n");
}
export function setupSourceAgent(
  form: HTMLFormElement,
  state: Snapshot,
  source?: Subscription,
) {
  const prefs = state.providerPreferences;
  const hwid = field(form, "sendHwid"),
    info = field(form, "sendDeviceInfo");
  const render = () => {
    const url = field(form, "url").value.trim();
    const reviewed = !form.querySelector<HTMLElement>("[data-review]")!.hidden;
    const replaced = !!(source && url);
    const https = reviewed || (url ? /^https:\/\//i.test(url) : source?.https);
    hwid.disabled = replaced;
    if (replaced) hwid.checked = false;
    info.disabled = !hwid.checked;
    if (info.disabled) info.checked = false;
    const ua = activeAgent(field(form, "userAgent").value || prefs?.userAgent || "", state.version);
    preview(
      form,
      ua,
      !!(https && hwid.checked && prefs?.hwidEnabled !== false),
      info.checked && prefs?.deviceEnabled !== false,
      deviceValues(state),
    );
    form.querySelector<HTMLElement>("[data-replaced]")!.hidden = !replaced;
  };
  bindAgent(form, source?.userAgent || "", false, render);
  hwid.onchange = render;
  info.onchange = render;
  return render;
}
export function sourcePreview() {
  return `<p data-replaced class="dialog-help" hidden>${t("Сохраните новую ссылку. Затем снова разрешите передачу данных в настройках подписки.", "Save the new URL, then reopen this subscription to grant device access.")}</p>
  ${agentFields()}<details class="provider-preview"><summary>${t("Заголовки запроса", "Request headers")}</summary><pre translate="no"></pre></details>`;
}

function warning(s: Subscription, state: Snapshot) {
  const warnings: string[] = [];
  const { usedBytes: used, totalBytes: total, expires } = s.quota;
  const threshold = state.providerPreferences?.trafficWarning ?? 90;
  if (threshold && total && used != null && used * 100 >= total * threshold) {
    warnings.push(
      used >= total
        ? t("Трафик исчерпан", "Traffic limit reached")
        : t(
            `Использовано ${Math.floor((used * 100) / total)}% трафика`,
            `${Math.floor((used * 100) / total)}% of traffic used`,
          ),
    );
  }
  if (state.providerPreferences?.expiryWarning !== false && expires) {
    const left = expires * 1000 - Date.now();
    const calendarDay = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86400000;
    const days = calendarDay(new Date(expires * 1000)) - calendarDay(new Date());
    if (left <= 0)
      warnings.push(t("Срок подписки истёк", "Subscription expired"));
    else if (days === 0)
      warnings.push(t("Срок подписки истекает сегодня", "Subscription expires today"));
    else if (days <= 3)
      warnings.push(
        t("Срок подписки скоро истечёт", "Subscription expires soon") +
          " · " +
          date(expires),
      );
  }
  return warnings.join(" · ");
}
export function providerReminders(state: Snapshot) {
  const messages = (state.subscriptions || []).flatMap((source) => {
    const message = warning(source, state);
    return message
      ? [`<p><bdi translate="no">${esc(source.name)}</bdi> · ${message}</p>`]
      : [];
  });
  return messages.length
    ? `<aside class="provider-notice" role="status">${messages.join("")}</aside>`
    : "";
}
export function expiryDate(value?: number | null) {
  if (!value || value < 0 || !Number.isFinite(value) || value > 8640000000000) return "";
  return new Date(value * 1000).toLocaleDateString(currentLanguage(), {
    day: "numeric", month: "short", year: "numeric",
  });
}
function date(value?: number | null) {
  if (!value || value > 8640000000000) return "—";
  return new Date(value * 1000).toLocaleString(t("ru-RU", "en-US"));
}
function bytes(n: number | null) {
  if (n == null) return "—";
  const unit =
    n < 1024 ? 0 : Math.min(4, Math.floor(Math.log(n) / Math.log(1024)));
  return (
    (n / 1024 ** unit).toLocaleString(t("ru-RU", "en-US"), {
      maximumFractionDigits: 2,
    }) +
    " " +
    [t("Б", "B"), "KiB", "MiB", "GiB", "TiB"][unit]
  );
}
export function subscriptionStats(s: Subscription, state: Snapshot) {
  const { usedBytes: used, totalBytes: total, expires } = s.quota;
  const remaining =
    used != null && total ? bytes(Math.max(0, total - used)) : "—";
  const message = warning(s, state);
  const fields = [
    [t("Серверы", "Servers"), String(s.profiles.length)],
    [t("Обновлено", "Updated"), date(s.lastSuccess)],
    [t("Изменено", "Changed"), date(s.lastChanged)],
    [
      t("Использовано", "Used"),
      bytes(used) +
        " / " +
        (total === 0 ? t("без лимита", "unlimited") : bytes(total)),
    ],
    [t("Осталось", "Remaining"), remaining],
    [t("Срок действия", "Expires"), date(expires)],
  ];
  const until = expiryDate(expires);
  return `<div class="provider-overview"><details>
      <summary>${t("Серверов: ", "Servers: ")}${s.profiles.length}${until ? " · " + t("до ", "until ") + until : ""}</summary>
      <dl class="provider-stats">${fields.map(([name, value]) => `<div><dt>${name}</dt><dd>${value}</dd></div>`).join("")}</dl>
    <div class="library-buttons">
      <span class="muted">${s.refreshHours ? t(`Каждые ${s.refreshHours} ч при работающем приложении`, `Every ${s.refreshHours} h while the app runs`) : t("Вручную", "Manual")}${s.vpnOnly ? t(" · Только через VPN", " · VPN only") : ""}</span>
    </div></details>
    ${s.hasProvider || s.lastChanged ? `<button class="button subtle" data-provider="${esc(s.id)}">${t("Провайдер и история", "Provider and history")}</button>` : ""}
    </div>
    ${message ? `<p class="provider-notice" role="status">${message}</p>` : ""}
    ${s.skippedLinks ? `<p class="provider-notice" role="status">${t("Пропущено неподдерживаемых или ошибочных ссылок", "Unsupported or invalid links skipped")}: ${s.skippedLinks}</p>` : ""}`;
}

export function providerSettings(state: Snapshot) {
  return `<article class="settings-card"><h2>${t("Подписки", "Subscriptions")}</h2>
    <div class="setting"><span>${t("Автообновление и список подписок только через VPN", "Scheduled refresh and VPN-only sources")}</span>
    <button class="button subtle" data-subscription-plan-open>${t("Расписание и VPN", "Schedule and VPN")}</button></div>
    <div class="setting"><span>${t("HWID, данные устройства, User-Agent и предупреждения", "HWID, device data, User-Agent and alerts")}</span>
    <button class="button subtle" data-hwid>${t("Настройки подписок", "Subscription settings")}</button></div></article>
    ${providerDialogs(state)}`;
}

export function providerDialogs(state: Snapshot) {
  const prefs = state.providerPreferences;
  const labels = [
    t("Платформа", "Platform"),
    t("Версия ОС", "OS version"),
    t("Модель", "Model"),
  ];
  const checked = (v?: boolean) => (v !== false ? "checked" : "");
  const threshold = prefs?.trafficWarning ?? 90;
  const recipients = (state.subscriptions || []).filter(
    (s) => s.https && s.sendHwid && prefs?.hwidEnabled !== false,
  );
  return subscriptionPlan(state) + `<dialog id="hwid-dialog" aria-labelledby="hwid-heading">
    <form autocomplete="off">
      <h2 id="hwid-heading">${t("Настройки подписок", "Subscription settings")}</h2>
      <p class="muted">${t("Настройки действуют только для запросов подписок. Данные устройства получают только выбранные в настройках подписки HTTPS-провайдеры.", "Only subscription requests use these settings. Only HTTPS providers with your consent receive device data.")}</p>
      <label><input name="hwidEnabled" type="checkbox" ${checked(prefs?.hwidEnabled)}> ${t("Разрешить передачу HWID", "Allow sending HWID")}</label>
      <label><input name="deviceEnabled" type="checkbox" ${checked(prefs?.deviceEnabled)}> ${t("Разрешить отправку данных устройства вместе с HWID", "Allow sending device details with HWID")}</label>
      <details>
        <summary>${t("Получатели данных устройства", "Device data recipients")} · ${recipients.length}</summary>
        <p class="dialog-help">${t("Разрешение меняется отдельно в каждой подписке на вкладке «Серверы».", "Grant access separately for each subscription on the Servers tab.")}</p>
        ${recipients.length ? `<ul>${recipients.map((s) => `<li><bdi translate="no">${esc(s.name)}</bdi> · HWID${s.sendDeviceInfo && prefs?.deviceEnabled !== false ? t(" и данные устройства", " and device details") : ""}</li>`).join("")}</ul>` : `<p>${t("Никому", "Nobody")}</p>`}
      </details>
      <label>${prefs?.hasCustomHwid ? t("Свой HWID", "Custom HWID") : t("Случайный HWID этой установки", "Random installation HWID")}
        <input id="device-id" aria-label="HWID" readonly placeholder="${mask}" spellcheck="false">
      </label>
      <div class="library-buttons">
        <button type="button" class="button subtle" data-hwid-reveal>${t("Показать", "Reveal")}</button>
        <button type="button" class="button subtle" data-hwid-copy>${t("Скопировать HWID", "Copy HWID")}</button>
      </div>
      <p role="status" id="hwid-message"></p>
      <details>
        <summary>${t("Изменить HWID и данные устройства", "Edit HWID and device details")}</summary>
        <p class="dialog-help">${t("Смена HWID может потребовать регистрации у провайдера. Новое значение будет использоваться для всех разрешённых подписок.", "Changing HWID may require re-registration. The new value applies to all approved subscriptions.")}</p>
        <label>${t("Новый HWID, 10–64 символа A–Z, a–z, 0–9, = или -", "New HWID, 10–64 characters A–Z, a–z, 0–9, = or -")}
          <input type="password" name="customHwid" autocomplete="new-password" maxlength="64" pattern="[a-zA-Z0-9=\\-]{10,64}" placeholder="${t("Без изменений", "Keep current")}">
        </label>
        ${prefs?.hasCustomHwid ? `<label><input type="checkbox" name="resetHwid"> ${t("Вернуть случайный HWID этой установки", "Restore this installation’s original HWID")}</label>` : ""}
        ${deviceKeys.map((key, i) => `<label>${labels[i]} · ${deviceHeaders[i]}<input name="${key}" pattern="[ -~]*" maxlength="${i === 2 ? 120 : 64}" value="${esc(prefs?.device[key] || "")}" placeholder="${esc(prefs?.defaults[key] || "")}"></label>`).join("")}
        <button type="button" class="button subtle" data-default-device>${t("Стандартные данные устройства", "Use device defaults")}</button>
      </details>
      ${agentFields()}
      <details class="provider-preview">
        <summary>${t("Заголовки при полном согласии", "Headers with full consent")}</summary><pre translate="no"></pre>
      </details>
      <label>${t("Предупреждать при расходе трафика", "Warn when traffic usage reaches")}
        <select name="trafficWarning">${[0, ...Array.from({ length: 21 }, (_, i) => 75 + i)].map((v) => `<option value="${v}" ${threshold === v ? "selected" : ""}>${v ? v + "%" : t("Выключено", "Off")}</option>`).join("")}</select>
      </label>
      <label><input type="checkbox" name="expiryWarning" ${checked(prefs?.expiryWarning)}> ${t("Напоминать за три дня и в день окончания подписки", "Remind me three days before expiry and on the expiry date")}</label>
      <p class="dialog-error" role="alert"></p>
      <div class="dialog-actions">
        <button type="button" class="button subtle" data-hwid-close>${t("Закрыть", "Close")}</button>
        <button type="submit" class="button">${t("Сохранить", "Save")}</button>
      </div>
    </form>
  </dialog>
  <dialog id="provider-details" aria-labelledby="provider-title">
    <h2 id="provider-title">${t("Провайдер и история", "Provider and history")}</h2>
    <div data-details></div>
    <p role="status"></p>
    <form method="dialog" class="dialog-actions"><button class="button">${t("Закрыть", "Close")}</button></form>
  </dialog>`;
}

export function bindProvider(
  root: HTMLElement,
  state: Snapshot,
  update: (next: Snapshot) => void,
) {
  const dialog = root.querySelector<HTMLDialogElement>("#hwid-dialog");
  if (!dialog) return;
  bindSubscriptionPlan(root, state, update);
  const form = dialog.querySelector("form")!;
  const value = form.querySelector<HTMLInputElement>("#device-id")!;
  const message = form.querySelector("#hwid-message")!;
  const error = form.querySelector(".dialog-error")!;
  const reveal = btn(form, "hwid-reveal");
  const reset = field(form, "resetHwid");
  const custom = field(form, "customHwid");
  let revealRequest = 0;
  const hide = () => {
    ++revealRequest;
    value.value = "";
    reveal.textContent = t("Показать", "Reveal");
  };
  const render = () => {
    custom.disabled = reset?.checked ?? false;
    preview(
      form,
      activeAgent(field(form, "userAgent").value, state.version),
      field(form, "hwidEnabled").checked,
      field(form, "deviceEnabled").checked,
      deviceValues(state, form),
    );
  };
  btn(root, "hwid").onclick = () => {
    bindAgent(
      form,
      state.providerPreferences?.userAgent || "",
      true,
      render,
    );
    dialog.showModal();
  };
  btn(form, "hwid-close").onclick = () => dialog.close();
  dialog.onclose = () => {
    hide();
    form.reset();
    custom.disabled = false;
    form.querySelectorAll("details").forEach((d) => (d.open = false));
    message.textContent = error.textContent = "";
  };
  reveal.onclick = async () => {
    if (value.value) return hide();
    reveal.disabled = true;
    const request = ++revealRequest;
    try {
      const current = await deviceId();
      if (dialog.open && request === revealRequest) {
        value.value = current;
        reveal.textContent = t("Скрыть", "Hide");
      }
    } catch {
      message.textContent = t("HWID недоступен", "HWID unavailable");
    } finally {
      reveal.disabled = false;
    }
  };
  btn(form, "hwid-copy").onclick = async () => {
    try {
      await invoke("copy_device_id");
      message.textContent = t("Текущий HWID скопирован", "Current HWID copied");
    } catch {
      message.textContent = t(
        "Покажите HWID и скопируйте вручную",
        "Reveal the HWID and copy it manually",
      );
    }
  };
  btn(form, "default-device").onclick = () => {
    for (const key of deviceKeys) field(form, key).value = "";
    render();
  };
  form.oninput = render;
  let saving = false;
  dialog.oncancel = (e) => {
    if (saving) e.preventDefault();
  };
  form.onsubmit = async (e) => {
    e.preventDefault();
    const submit = form.querySelector<HTMLButtonElement>("[type=submit]")!;
    if (submit.disabled) return;
    saving = submit.disabled = btn(form, "hwid-close").disabled = true;
    const input = {
      hwidEnabled: field(form, "hwidEnabled").checked,
      deviceEnabled: field(form, "deviceEnabled").checked,
      customHwid: custom.value,
      userAgent: field(form, "userAgent").value,
      device: Object.fromEntries(
        deviceKeys.map((key) => [key, field(form, key).value.trim()]),
      ),
      trafficWarning: Number(field(form, "trafficWarning").value),
      expiryWarning: field(form, "expiryWarning").checked,
    };
    try {
      const next = await call("save_provider_preferences", {
        input,
        resetHwid: !!reset?.checked,
      });
      dialog.close();
      update(next);
    } catch {
      error.textContent = t(
        "Проверьте значения и доступ к хранилищу. Используйте печатные символы ASCII.",
        "Check values and storage access. Use printable ASCII characters.",
      );
    } finally {
      saving = submit.disabled = btn(form, "hwid-close").disabled = false;
    }
  };
  bindDetails(root);
}

function subscriptionPlan(state: Snapshot) {
  const sources = state.subscriptions || [];
  return `<dialog id="subscription-plan" aria-labelledby="subscription-plan-heading">
    <form>
      <h2 id="subscription-plan-heading">${t("Расписание и VPN", "Schedule and VPN")}</h2>
      <p class="muted">${t("Автообновление работает, пока Moth запущен. Для отмеченных подписок прямой запрос запрещён даже при остановке VPN.", "Automatic refresh runs while Moth is running. Marked subscriptions never use a direct request, even if the VPN stops.")}</p>
      ${sources.length ? `
        <label>${t("Интервал для всех подписок", "Interval for all subscriptions")}
          <select name="allHours"><option value="" selected>${t("Не менять", "No change")}</option>${refreshOptions(-1)}</select>
        </label>
        <div class="subscription-plan-grid">${sources.map((s) => `
          <fieldset data-plan-source="${esc(s.id)}">
            <legend><bdi translate="no">${esc(s.name)}</bdi></legend>
            <label>${t("Автообновление", "Automatic refresh")}
              <select name="refreshHours">${refreshOptions(s.refreshHours)}</select>
            </label>
            <label><input type="checkbox" name="vpnOnly" ${s.vpnOnly ? "checked" : ""}>
              ${t("Только через VPN", "VPN only")}
            </label>
          </fieldset>
        `).join("")}</div>`
        : `<p>${t("Нет подписок. Добавьте подписку на вкладке «Серверы».", "No subscriptions yet. Add one on the Servers tab.")}</p>`}
      <p class="dialog-error" role="alert"></p>
      <div class="dialog-actions">
        <button type="button" class="button subtle" data-subscription-plan-close>${t("Закрыть", "Close")}</button>
        <button type="submit" class="button" ${sources.length ? "" : "disabled"}>${t("Сохранить расписание", "Save schedule")}</button>
      </div>
    </form>
  </dialog>`;
}

function bindSubscriptionPlan(
  root: HTMLElement,
  state: Snapshot,
  update: (next: Snapshot) => void,
) {
  const dialog = root.querySelector<HTMLDialogElement>("#subscription-plan")!;
  const form = dialog.querySelector("form")!;
  const close = btn(form, "subscription-plan-close");
  const save = form.querySelector<HTMLButtonElement>("[type=submit]")!;
  const all = form.querySelector<HTMLSelectElement>("[name=allHours]");
  const error = form.querySelector<HTMLElement>(".dialog-error")!;
  root.querySelectorAll<HTMLButtonElement>("[data-subscription-plan-open]")
    .forEach((open) => {
      open.onclick = () => {
        form.reset();
        error.textContent = "";
        dialog.showModal();
      };
    });
  close.onclick = () => dialog.close();
  dialog.oncancel = (e) => { if (close.disabled) e.preventDefault(); };
  if (all) all.onchange = () => {
    if (!all.value) return;
    form.querySelectorAll<HTMLSelectElement>("[name=refreshHours]")
      .forEach((select) => (select.value = all.value));
    all.value = "";
  };
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (save.disabled) return;
    const rows = new Map((state.subscriptions || []).map((s) => [s.id, s]));
    const changes = Array.from(form.querySelectorAll<HTMLFieldSetElement>("[data-plan-source]"))
      .flatMap((row) => {
        const id = row.dataset.planSource!;
        const before = rows.get(id)!;
        const refreshHours = Number(row.querySelector("select")!.value);
        const vpnOnly = row.querySelector("input")!.checked;
        return refreshHours !== before.refreshHours || vpnOnly !== before.vpnOnly
          ? [{ id, refreshHours, vpnOnly }]
          : [];
      });
    if (!changes.length) return dialog.close();
    error.textContent = "";
    close.disabled = save.disabled = true;
    try {
      const next = await call("save_subscription_plan", { changes });
      dialog.close();
      update(next);
    } catch (e) {
      error.textContent = String(e);
    } finally {
      close.disabled = save.disabled = false;
    }
  };
}

type Change = {
  at: number;
  added: string[];
  changed: string[];
  removed: string[];
  metadata: boolean;
  policy: boolean;
  truncated: boolean;
};
type Details = {
  announcement: string;
  links: ["support" | "website" | "news", string][];
  logo: boolean;
  history: Change[];
  responseNames?: { headers: string[]; fields: string[] } | null;
};
function changeHtml(entry: Change) {
  const list = (title: string, names: string[]) =>
    names.length
      ? `<h4>${title} (${names.length})</h4><ul translate="no">${names.map((n) => `<li><bdi>${esc(n)}</bdi></li>`).join("")}</ul>`
      : "";
  return `<details data-subscription-change><summary>${date(entry.at)} · +${entry.added.length} / ~${entry.changed.length} / −${entry.removed.length}</summary>
    ${entry.metadata ? `<p>${t("Изменились условия или сведения провайдера", "Provider details or terms changed")}</p>` : ""}
    ${entry.policy ? `<p>${t("Изменён профиль Clash", "Clash profile changed")}</p>` : ""}
    ${list(t("Добавлены", "Added"), entry.added)}
    ${list(t("Изменены", "Changed"), entry.changed)}
    ${list(t("Удалены", "Removed"), entry.removed)}
    ${entry.truncated ? `<p>${t("Показано до 500 имён в каждой группе", "Up to 500 names per group")}</p>` : ""}
    </details>`;
}
function responseNamesHtml(details: Details) {
  const values = (names?: string[]) => Array.isArray(names) ? names
    .filter(n => typeof n === "string" && /^[a-z][a-z0-9-]{0,40}$/.test(n)).slice(0, 16)
    .map(n => `<li><code>${esc(n)}</code></li>`).join("") : "";
  const http = values(details.responseNames?.headers);
  const fields = values(details.responseNames?.fields);
  const none = `<p>${t("Нет записей","No entries")}</p>`;
  return `<details data-response-names><summary>${t("Заголовки и поля ответа", "Response header and field names")}</summary>
    <p class="muted">${t("Только известные имена, без значений и адресов. Данные в памяти после успешного обновления списка серверов.", "Only recognized names, without values or addresses. Kept in memory after a successful server-list refresh.")}</p>
    ${details.responseNames ? `<h4>HTTP</h4>${http ? `<ul translate="no">${http}</ul>` : none}<h4>${t("Тело ответа","Response body")}</h4>${fields ? `<ul translate="no">${fields}</ul>` : none}` : `<p>${t("Обновите список серверов подписки.","Refresh this subscription’s server list.")}</p>`}
    </details>`;
}
function bindDetails(root: HTMLElement) {
  const dialog = root.querySelector<HTMLDialogElement>("#provider-details")!;
  const content = dialog.querySelector<HTMLElement>("[data-details]")!;
  const status = dialog.querySelector("[role=status]")!;
  let generation = 0;
  dialog.onclose = () => {
    ++generation;
    content.replaceChildren();
    status.textContent = "";
  };
  root.querySelectorAll<HTMLButtonElement>("[data-provider]").forEach((b) => {
    b.onclick = async () => {
      const id = b.dataset.provider!;
      const request = ++generation;
      dialog.showModal();
      status.textContent = t("Загрузка…", "Loading…");
      try {
        const d = await invoke<Details>("provider_details", { id });
        if (request !== generation || !dialog.open) return;
        status.textContent = "";
        const names = {
          support: t("Поддержка", "Support"),
          website: t("Сайт", "Website"),
          news: t("Новости", "News"),
        };
        content.innerHTML = `${d.announcement ? `<p class="announcement" translate="no" dir="auto">${esc(d.announcement)}</p>` : ""}
          ${d.logo ? `<button type="button" class="button subtle" data-logo>${t("Загрузить логотип с сервера подписки", "Load logo from subscription server")}</button>` : ""}
          ${d.links.length ? `<p class="dialog-help">${t("Ссылки могут содержать данные доступа. Не пересылайте их.", "Links may include access tokens. Keep them private.")}</p>` : ""}
          ${d.links.map(([key, origin], i) => `<button class="button subtle" data-link="${i}">${t("Копировать", "Copy")} · ${names[key]} · ${esc(origin)}</button>`).join("")}
          ${experiencePreferences().subscriptionHistory ? d.history.map(changeHtml).join("") : ""}${responseNamesHtml(d)}`;
        content
          .querySelectorAll<HTMLButtonElement>("[data-link]")
          .forEach((link) => {
            link.onclick = async () => {
              const [kind, origin] = d.links[Number(link.dataset.link)];
              try {
                await invoke("copy_provider_link", { id, kind, origin });
                if (request === generation)
                  status.textContent = t("Ссылка скопирована", "Link copied");
              } catch {
                if (request === generation)
                  status.textContent = t(
                    "Не удалось скопировать ссылку",
                    "Could not copy the link",
                  );
              }
            };
          });
        const logo = btn(content, "logo");
        if (logo)
          logo.onclick = async () => {
            logo.disabled = true;
            try {
              const data = await invoke<number[]>("provider_logo", { id });
              if (request !== generation) return;
              let binary = "";
              for (const byte of data) binary += String.fromCharCode(byte);
              const image = new Image(72, 72);
              image.alt = t("Логотип провайдера", "Provider logo");
              image.src = "data:image/png;base64," + btoa(binary);
              await image.decode();
              logo.replaceWith(image);
            } catch {
              if (request === generation)
                status.textContent = t(
                  "Нужен доступный PNG до 512×512 и 128 КиБ",
                  "Requires an accessible PNG up to 512×512 and 128 KiB",
                );
              logo.disabled = false;
            }
          };
      } catch {
        if (request === generation)
          status.textContent = t("Сведения недоступны", "Details unavailable");
      }
    };
  });
}
