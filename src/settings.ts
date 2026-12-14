import {
  call,
  type Snapshot,
  type ConnectionSettings,
  type RoutingRule,
} from "./api";
import { invoke } from "@tauri-apps/api/core";
import { currentLanguage } from "./preferences";
const t = (ru:string,en:string) => currentLanguage() === "en" ? en : ru;
const e = (s: string) =>
  s.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
export const defaultSettings: ConnectionSettings = {
  mtu: 1500,
  ipv6: true,
  dns: "https://1.1.1.1/dns-query",
  bootstrapDns: "https://1.1.1.1/dns-query",
  rules: [],
  splitMode: "bypass",
  splitApps: [],
  healthEnabled: false,
  healthIntervalSeconds: 300,
  healthUrl: "https://cp.cloudflare.com/generate_204",
  autoReconnect: false,
  failover: false,
  autoConnect: false,
  theme: "system",
  language: "ru",
};
const dnsPresets = [
  ["https://1.1.1.1/dns-query","Cloudflare (1.1.1.1)"],
  ["https://8.8.8.8/dns-query","Google (8.8.8.8)"],
  ["https://9.9.9.9/dns-query","Quad9 (9.9.9.9)"],
  ["https://94.140.14.14/dns-query","AdGuard (94.140.14.14)"],
];
const probePresets = [
  ["https://www.gstatic.com/generate_204","Google"],
  ["https://cp.cloudflare.com/generate_204","Cloudflare"],
  ["https://captive.apple.com/hotspot-detect.html","Apple"],
];
let draft: ConnectionSettings | null = null;
const options = (choices: string[][], value: string) =>
  choices
    .map(
      ([key, label]) =>
        `<option value="${key}" ${key === value ? "selected" : ""}>${label}</option>`,
    )
    .join("");
export function networkSettingsHtml(state: Snapshot): string {
  const s = draft || { ...defaultSettings, ...state.settings };
  const check = (name: keyof ConnectionSettings, label: string) =>
    `<label><input type="checkbox" name="${name}" ${s[name] ? "checked" : ""}> ${label}</label>`;
  return `<article class="settings-card"><h2>Сеть и поведение подключения</h2><form id="network-settings" class="network-form">
  <p class="muted">Сетевые настройки применяются при следующем подключении. Общий DNS остаётся внутри VPN, в том числе при разделении приложений.</p>
  <div class="network-grid"><label>MTU<input name="mtu" type="number" min="1280" max="9000" required value="${s.mtu}"></label><label>${t("DNS туннеля (IP, HTTPS или tls://)","Tunnel DNS (IP, HTTPS or tls://)")}<input name="dns" required value="${e(s.dns)}"></label><label>${t("DNS для имени резолвера (числовой IP в адресе)", "DNS for resolving the resolver name (numeric IP address)")}<input name="bootstrapDns" required value="${e(s.bootstrapDns)}"></label></div>
  <label>${t("Предустановки DNS", "DNS presets")}<select data-dns-preset>${options([["",t("Свой адрес","Custom address")], ...dnsPresets], s.dns)}</select></label>
  <p class="muted">${t("В системном туннеле обычного профиля DNS идёт через VPN. До подключения имя VPN-сервера разрешает ОС.", "The system tunnel on a regular profile routes DNS through VPN. The OS resolves the VPN server name before connecting.")}</p>
  <p class="muted">${t("Изменения сети применятся при следующем подключении.", "Network changes take effect on the next connection.")}</p>
  <label>${t("Стек TUN","TUN stack")}<select name="tunStack">${options([["gvisor","gVisor"],["mixed","Mixed"],["system","System"]],s.tunStack||"gvisor")}</select></label>
  <p class="muted">${t("По умолчанию используется gVisor. Mixed и System экспериментальны. Они могут менять обработку TCP и UDP. Для сравнения переподключитесь.","gVisor is the default. Mixed and System are experimental and may change TCP and UDP behavior. Reconnect to compare.")}</p>
  ${check("ipv6", "IPv6 через VPN; при выключении IPv6 в туннеле блокируется")}
  <h3>Правила маршрутизации</h3><p class="muted">Правила применяются сверху вниз. VPN-only обновления подписок всегда идут через VPN.</p>
  <div class="actions">
    <button class="button subtle" type="button" data-import-rules>${t("Загрузить правила","Import file")}</button>
    <button class="button subtle" type="button" data-paste-rules>${t("Вставить правила","Paste rules")}</button>
    <input type="file" accept=".txt,text/plain" hidden data-rules-file>
    <button class="button subtle" type="button" data-export-rules ${s.rules.length?"":"disabled"}>${t("Скачать правила","Export rules")}</button>
  </div>
  <p class="muted">${t("Проверенные строки добавляются в конец. Отключённые правила экспортируются как комментарии.","Reviewed rules are appended. Disabled rules are exported as comments.")}</p>
  <div class="routing-rules">${s.rules
    .map(
      (r, index) =>
        `<fieldset data-rule="${e(r.id)}"><legend>Правило</legend><label><input data-rule-enabled type="checkbox" ${r.enabled ? "checked" : ""}> Включено</label><input data-rule-name value="${e(r.name)}" placeholder="Название" maxlength="80" aria-label="Название правила"><select data-rule-kind aria-label="Тип правила">${options(
          [
            ["domain", "Домен"],
            ["suffix", "Суффикс домена"],
            ["keyword", "Ключевое слово"],
            ["cidr", "IP CIDR"],
          ],
          r.kind,
        )}</select><input data-rule-value value="${e(r.value)}" placeholder="example.com или 192.0.2.0/24" required aria-label="Значение правила"><select data-rule-target aria-label="Действие правила">${options(
          [
            ["proxy", "VPN"],
            ["direct", "Напрямую"],
            ["block", "Блокировать"],
          ],
          r.target,
        )}</select><button type="button" class="button subtle" data-rule-up="${e(r.id)}" ${index === 0 ? "disabled" : ""} aria-label="${t("Переместить правило выше","Move rule up")}">↑</button><button type="button" class="button subtle" data-rule-down="${e(r.id)}" ${index === s.rules.length - 1 ? "disabled" : ""} aria-label="${t("Переместить правило ниже","Move rule down")}">↓</button><button type="button" class="delete" data-rule-remove="${e(r.id)}">${t("Удалить правило","Delete rule")}</button></fieldset>`,
    )
    .join(
      "",
    )}</div><button type="button" class="button subtle" data-rule-add>Добавить правило</button>
  <h3>Разделение приложений</h3><label>Режим<select name="splitMode">${options(
    [
      ["bypass", "Выбранные приложения напрямую"],
      ["only", "Только выбранные приложения через VPN"],
    ],
    s.splitMode,
  )}</select></label><label>Абсолютные пути исполняемых файлов, по одному на строку<textarea name="splitApps" rows="3" spellcheck="false">${e(s.splitApps.join("\n"))}</textarea></label><p class="muted">${t("Используются пути процессов этой ОС, а не Android package IDs. Пустой список отправляет все приложения через VPN. Неопознанные процессы не отправляются напрямую по этому списку. При включённой блокировке сети разделение недоступно.", "Use executable paths for this OS, not Android package IDs. An empty list sends all apps through the VPN. Unidentified processes do not go direct based on this list. Split tunneling is unavailable while the kill switch is active.")}</p>
  <h3>Восстановление и проверки</h3>${check("autoReconnect", "Восстанавливать подключение после сбоя, сна или смены сети")}${check("healthEnabled", "Проверять доступность HTTPS через активный туннель")}${check("failover", "После повторных ошибок выбирать доступный сервер")}${check("autoConnect", t("Подключаться к последнему серверу при запуске приложения", "Connect to the last server when Moth starts"))}
  ${check("autoSelectOnConnect", t("При подключении выбирать быстрый сервер по свежим замерам группы", "Prefer the fastest recently tested server in this group when connecting"))}
  <div class="network-grid"><label>URL HTTPS-проверки<input name="healthUrl" required value="${e(s.healthUrl)}"></label><label>Интервал<select name="healthIntervalSeconds">${options(
    [
      ["60", "1 минута"],
      ["120", "2 минуты"],
      ["300", "5 минут"],
      ["600", "10 минут"],
      ["900", "15 минут"],
    ],
    String(s.healthIntervalSeconds),
  )}</select></label><label>${t("Тайм-аут контроля (мс)","Tunnel check timeout (ms)")}<input name="healthTimeoutMs" type="number" min="1000" max="60000" required value="${s.healthTimeoutMs ?? 8000}"></label></div>
  <h3>${t("Проверка серверов","Server checks")}</h3>
  <div class="network-grid">
    <label>${t("Метод","Method")}<select name="probeMode">${options([
      ["full",t("Полная (HTTPS)","Full (HTTPS)")],
      ["latency",t("Повторный запрос (HTTPS)","Second request (HTTPS)")],
      ["tcp",t("Только TCP-порт","TCP port only")],
    ],s.probeMode ?? "full")}</select></label>
    <label>${t("Адрес HTTPS-проверки серверов","Server HTTPS check URL")}<input name="probeUrl" maxlength="2048" placeholder="${e(s.healthUrl)}" value="${e(s.probeUrl ?? "")}"></label>
    <label>${t("Готовые адреса","HTTPS presets")}<select data-probe-preset>${options([["",t("Свой или как у туннеля","Custom or same as tunnel")], ...probePresets],s.probeUrl ?? "")}</select></label>
    <label>${t("Тайм-аут замера (мс)","Server check timeout (ms)")}<input name="probeTimeoutMs" type="number" required min="500" max="30000" value="${s.probeTimeoutMs ?? 12000}"></label>
    <label>${t("Одновременные проверки","Parallel checks")}<input name="probeParallel" type="number" required min="1" max="4" value="${s.probeParallel ?? 1}"></label>
    <label>${t("Срок годности замера для автовыбора","Reuse recent checks for")}<select name="autoSelectReuseMinutes">${options([5,15,30,60].map(n=>[String(n),t(`${n} мин`,`${n} min`)]), String(s.autoSelectReuseMinutes ?? 30))}</select></label>
  </div>
  <p class="muted">${t("TCP проверяет только порт. Такой замер не участвует в автовыборе, не проверяет VPN и недоступен при включённой блокировке сети.","TCP only checks the port. It cannot verify a VPN or select a server automatically, and is unavailable while the kill switch is active.")}</p>
  <p role="alert" class="dialog-error"></p><div class="dialog-actions"><button type="button" class="button subtle" data-settings-reset>Отменить изменения</button><button class="button">Сохранить настройки</button></div></form></article>
  <dialog id="routing-import" aria-labelledby="routing-import-title">
    <h2 id="routing-import-title">${t("Импорт правил","Import routing rules")}</h2>
    <label>${t("Текст правил","Rules text")}<textarea data-rules-text rows="6" maxlength="65536" spellcheck="false"></textarea></label>
    <div class="network-grid">
      <label>${t("Тип по умолчанию","Default type")}<select data-default-kind>${options([["domain",t("Точный домен","Exact domain")],["suffix",t("Суффикс","Domain suffix")],["keyword",t("Часть имени","Domain keyword")],["cidr","CIDR"]],"suffix")}</select></label>
      <label>${t("Действие по умолчанию","Default action")}<select data-default-target>${options([["proxy","VPN"],["direct",t("Напрямую","Direct")],["block",t("Блокировать","Block")]],"proxy")}</select></label>
    </div>
    <p class="muted" role="status" data-rules-summary></p>
    <div class="dialog-actions">
      <button type="button" class="button subtle" data-rules-cancel>${t("Отмена","Cancel")}</button>
      <button type="button" class="button subtle" data-rules-preview>${t("Проверить строки","Review lines")}</button>
      <button type="button" class="button" data-rules-apply disabled>${t("Добавить в черновик","Add to draft")}</button>
    </div>
  </dialog>`;
}
export function bindNetworkSettings(
  root: HTMLElement,
  state: Snapshot,
  update: (s: Snapshot) => void,
  render: () => void,
) {
  const form = root.querySelector<HTMLFormElement>("#network-settings");
  if (!form) return;
  const field = (name: string) =>
    form.elements.namedItem(name) as HTMLInputElement;
  const read = (): ConnectionSettings => ({
    tunStack: field("tunStack").value as ConnectionSettings["tunStack"],
    mtu: Number(field("mtu").value),
    ipv6: field("ipv6").checked,
    dns: field("dns").value,
    bootstrapDns: field("bootstrapDns").value,
    splitMode: field("splitMode").value as "bypass" | "only",
    splitApps: field("splitApps")
      .value.split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean),
    healthEnabled: field("healthEnabled").checked,
    healthIntervalSeconds: Number(field("healthIntervalSeconds").value),
    healthUrl: field("healthUrl").value.trim(),
    healthTimeoutMs: Number(field("healthTimeoutMs").value),
    probeUrl: field("probeUrl").value.trim() || null,
    probeMode: field("probeMode").value as ConnectionSettings["probeMode"],
    probeTimeoutMs: Number(field("probeTimeoutMs").value),
    probeParallel: Number(field("probeParallel").value),
    autoSelectReuseMinutes: Number(field("autoSelectReuseMinutes").value),
    autoSelectOnConnect: field("autoSelectOnConnect").checked,
    autoReconnect: field("autoReconnect").checked,
    failover: field("failover").checked,
    autoConnect: field("autoConnect").checked,
    theme: state.settings?.theme || defaultSettings.theme,
    language: state.settings?.language || defaultSettings.language,
    rules: Array.from(form.querySelectorAll<HTMLElement>("[data-rule]")).map(
      (row) => ({
        id: row.dataset.rule!,
        name: row.querySelector<HTMLInputElement>("[data-rule-name]")!.value,
        enabled: row.querySelector<HTMLInputElement>("[data-rule-enabled]")!
          .checked,
        kind: row.querySelector<HTMLSelectElement>("[data-rule-kind]")!
          .value as RoutingRule["kind"],
        value: row.querySelector<HTMLInputElement>("[data-rule-value]")!.value,
        target: row.querySelector<HTMLSelectElement>("[data-rule-target]")!
          .value as RoutingRule["target"],
      }),
    ),
  });
  const bindPreset = (selector: string, fieldName: string) => {
    const menu = form.querySelector<HTMLSelectElement>(selector)!;
    const input = field(fieldName);
    menu.onchange = () => {
      if (menu.value) input.value = menu.value;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    };
    input.addEventListener("input", () => {
      menu.value = Array.from(menu.options).find(o => o.value === input.value)?.value ?? "";
    });
  };
  bindPreset("[data-dns-preset]", "dns");
  bindPreset("[data-probe-preset]", "probeUrl");
  const picker=form.querySelector<HTMLInputElement>("[data-rules-file]")!;
  form.querySelector<HTMLButtonElement>("[data-import-rules]")!.onclick=()=>picker.click();
  const dialog = root.querySelector<HTMLDialogElement>("#routing-import")!;
  const text = dialog.querySelector<HTMLTextAreaElement>("[data-rules-text]")!;
  const kind = dialog.querySelector<HTMLSelectElement>("[data-default-kind]")!;
  const target = dialog.querySelector<HTMLSelectElement>("[data-default-target]")!;
  const summary = dialog.querySelector<HTMLElement>("[data-rules-summary]")!;
  const apply = dialog.querySelector<HTMLButtonElement>("[data-rules-apply]")!;
  type Preview = { rules: RoutingRule[]; invalid: number; duplicates: number; overLimit: number };
  let preview: Preview | undefined;
  let revision = 0;
  const invalidate = () => {
    revision++;
    preview = undefined;
    apply.disabled = true;
    summary.textContent = "";
  };
  const openRules = (source: string) => {
    if (!dialog.isConnected || dialog.open) return;
    invalidate();
    text.value = source;
    kind.value = "suffix";
    target.value = "proxy";
    dialog.showModal();
    text.focus();
  };
  text.oninput = kind.onchange = target.onchange = dialog.onclose = invalidate;
  dialog.querySelector<HTMLButtonElement>("[data-rules-cancel]")!.onclick = () => dialog.close();
  form.querySelector<HTMLButtonElement>("[data-paste-rules]")!.onclick = () => openRules("");
  picker.onchange = async () => {
    const file = picker.files?.[0];
    picker.value = "";
    if (!file) return;
    try {
      if (file.size > 65536) throw new Error();
      openRules(await file.text());
    } catch {
      form.querySelector("[role=alert]")!.textContent = t("Допустим текстовый файл до 64 КиБ.","Choose a text file up to 64 KiB.");
    }
  };
  dialog.querySelector<HTMLButtonElement>("[data-rules-preview]")!.onclick = async () => {
    invalidate();
    const requested = revision;
    try {
      const result = await invoke<Preview>("preview_routing_rules", {
        text: text.value, defaultKind: kind.value, defaultTarget: target.value, existing: read().rules,
      });
      if (requested !== revision || !dialog.open || !dialog.isConnected) return;
      preview = result;
      summary.textContent = t(
        `Добавятся: ${result.rules.length}. Ошибки: ${result.invalid}. Повторы: ${result.duplicates}. Сверх лимита: ${result.overLimit}.`,
        `Add: ${result.rules.length}. Invalid: ${result.invalid}. Duplicates: ${result.duplicates}. Over limit: ${result.overLimit}.`,
      );
      apply.disabled = result.rules.length === 0;
    } catch {
      if (requested === revision)
        summary.textContent = t("Не удалось прочитать правила. Проверьте формат и лимит 64 КиБ.","Rules could not be read. Check the format and the 64 KiB limit.");
    }
  };
  apply.onclick = () => {
    if (!preview?.rules.length) return;
    draft = read();
    draft.rules.push(...preview.rules);
    dialog.close();
    render();
  };
  form.querySelector<HTMLButtonElement>("[data-export-rules]")!.onclick=async()=>{
    const rules=read().rules;
    const text=rules.map(r=>(r.enabled?"":"# moth-disabled ")+(r.kind==="cidr"?"ip":r.kind)+":"+r.value+" "+r.target+(r.name?" # "+r.name:"")+"\n").join("");
    try {
      const parsed=await invoke<RoutingRule[]>("parse_routing_rules",{text});
      if(parsed.length!==rules.length||parsed.some((r,i)=>r.value!==rules[i].value||r.name!==rules[i].name||r.kind!==rules[i].kind||r.target!==rules[i].target||r.enabled!==rules[i].enabled))throw new Error();
      const a=document.createElement("a");a.href=URL.createObjectURL(new Blob([text],{type:"text/plain;charset=utf-8"}));
      a.download="moth-rules.txt";a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);
    }catch{form.querySelector("[role=alert]")!.textContent=t("Правила нельзя перенести без потерь. Проверьте значения и имена.","Rules cannot be exported without loss. Check the names and values.");}
  };
  form.oninput = () => {
    draft = read();
  };
  form.onchange = () => {
    draft = read();
  };
  form.querySelector<HTMLButtonElement>("[data-rule-add]")!.onclick = () => {
    draft = read();
    draft.rules.push({
      id: crypto.randomUUID(),
      name: "",
      enabled: true,
      kind: "domain",
      value: "",
      target: "proxy",
    });
    render();
  };
  form.querySelectorAll<HTMLButtonElement>("[data-rule-remove]").forEach(
    (b) =>
      (b.onclick = () => {
        if (!confirm(t("Удалить правило из черновика?","Remove this rule from the draft?"))) return;
        draft = read();
        draft.rules = draft.rules.filter((r) => r.id !== b.dataset.ruleRemove);
        render();
      }),
  );
  form.querySelectorAll<HTMLButtonElement>("[data-rule-up], [data-rule-down]").forEach(b => {
    b.onclick = () => {
      draft = read();
      const i = draft.rules.findIndex(r => r.id === (b.dataset.ruleUp || b.dataset.ruleDown));
      const next = i + (b.dataset.ruleUp ? -1 : 1);
      if (i < 0 || next < 0 || next >= draft.rules.length) return;
      [draft.rules[i], draft.rules[next]] = [draft.rules[next], draft.rules[i]];
      render();
    };
  });
  form.querySelector<HTMLButtonElement>("[data-settings-reset]")!.onclick =
    () => {
      draft = null;
      render();
    };
  form.onsubmit = async (event) => {
    event.preventDefault();
    draft = read();
    try {
      const next = await call("save_connection_settings", { input: draft });
      draft = null;
      update(next);
    } catch (error) {
      form.querySelector("[role=alert]")!.textContent = String(error);
    }
  };
}
