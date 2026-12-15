import { icon } from "./artwork";
import { escapeHtml as esc } from "./text";
import {
  call,
  probe,
  type Profile,
  type ProbeMode,
  type ServerFilter,
  type Snapshot,
} from "./api";
import { currentLanguage } from "./preferences";
import { experiencePreferences, saveExperience, type ServerSort } from "./experience";
import "./serverList.css";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const disabled = (v: boolean) => (v ? "disabled" : "");
const checked = (v: boolean) => (v ? "checked" : "");
const defaults: ServerFilter = {
  mode: "exclude",
  keywords: [],
  hideUnavailable: false,
};

type Measurement = {
  mode: ProbeMode;
  at: number;
  latency?: number;
  code?: string;
};
type Batch = {
  snapshot: Snapshot;
  ids: Set<string>;
  total: number;
  done: number;
  cancelled: boolean;
  auto: boolean;
  saving: boolean;
};
const results = new Map<string, Measurement>();
let probeOptionsKey = "";
const modeOf = (state: Snapshot) => state.settings?.probeMode ?? "full";
const reuseMs = (state: Snapshot) => (state.settings?.autoSelectReuseMinutes ?? 30) * 60_000;
function probeKey(state: Snapshot) {
  const mode = modeOf(state);
  return JSON.stringify([mode, mode === "tcp" ? "" :
    state.settings?.probeUrl ?? state.settings?.healthUrl ?? "https://cp.cloudflare.com/generate_204",
    state.settings?.probeTimeoutMs ?? 12000]);
}
function syncProbeOptions(state: Snapshot) {
  const next = probeKey(state);
  if (next !== probeOptionsKey) {
    results.clear();
    probeOptionsKey = next;
    if (batch) batch.cancelled = true;
  }
}
function freshWinner(ids: string[], state: Snapshot) {
  if (!ids.length || modeOf(state) === "tcp") return undefined;
  const now = Date.now();
  let best: { id: string; ms: number } | undefined;
  for (const id of ids) {
    const sample = results.get(id);
    if (!sample || sample.mode !== modeOf(state) || now < sample.at || now - sample.at > reuseMs(state)) return undefined;
    if (sample.latency !== undefined && (!best || sample.latency < best.ms))
      best = { id, ms: sample.latency };
  }
  return best?.id;
}
export function recentlyMeasuredServer(state: Snapshot) {
  if (!state.settings?.autoSelectOnConnect || !state.selected) return undefined;
  syncProbeOptions(state);
  const excluded = new Set([...(state.filteredOut ?? []), ...(state.archived ?? [])]);
  if (excluded.has(state.selected)) return undefined;
  const group = state.subscriptions?.find(s => s.profiles.includes(state.selected!));
  const subscribed = new Set((state.subscriptions ?? []).flatMap(s => s.profiles));
  return freshWinner(state.profiles
    .filter(p => !excluded.has(p.id) && (group ? group.profiles.includes(p.id) : !subscribed.has(p.id)))
    .map(p => p.id), state);
}
let batch: Batch | undefined;
let notice = "";
let query = "";
let onlyFavorites = false;
let scope = "";
let savingFilter = false;

document.addEventListener("keydown", (event) => {
  if (
    !event.ctrlKey ||
    event.shiftKey ||
    event.altKey ||
    event.code !== "KeyF" ||
    document.querySelector("dialog[open]")
  )
    return;
  const search = document.querySelector<HTMLInputElement>("#server-search");
  if (!search) return;
  event.preventDefault();
  search.focus();
  search.select();
});

const checkErrors: Record<string, [string, string]> = {
  probeFailed: ["Не пройдена HTTPS-проверка", "HTTPS check failed"],
  probeTls: ["Ошибка TLS", "TLS error"],
  probeDns: ["Ошибка DNS", "DNS error"],
  probeTransport: ["Ошибка транспорта", "Transport error"],
  probeTimeout: ["Превышено время ожидания", "Timed out"],
  probeRemote: ["Ошибка удалённого сервера", "Remote server error"],
};
const localErrors: Record<string, [string, string]> = {
  busy: ["Служба занята", "Service busy"],
  engineUnavailable: ["Ядро недоступно", "Engine unavailable"],
  invalidProfile: ["Параметры отклонены", "Profile rejected"],
  unsupported: ["Метод недоступен", "Check method unavailable"],
};
function describe(result?: Measurement) {
  if (!result) return "";
  if (result.latency !== undefined)
    return `${result.mode === "tcp" ? "TCP" : result.mode === "latency" ? t("HTTPS повторно","HTTPS second request") : "HTTPS"} · ${result.latency} ${t("мс", "ms")}`;
  const code = result.code || "";
  const pair = Object.hasOwn(checkErrors, code)
    ? checkErrors[code]
    : Object.hasOwn(localErrors, code)
      ? localErrors[code]
      : undefined;
  return pair ? t(...pair) : t("Проверка не выполнена", "Check could not run");
}

function list(state: Snapshot) {
  syncProbeOptions(state);
  const sources = state.subscriptions || [];
  const archived = new Set(state.archived);
  const favorites = new Set(state.favorites);
  const excluded = new Set(state.filteredOut);
  const groups = new Map([
    ["local", t("Мои серверы", "My servers")],
    ...sources.map((s) => [s.id, s.name] as [string, string]),
    [
      "archive",
      t("Сохранённые из прежнего списка", "Retained from an earlier list"),
    ],
  ]);
  const source = new Map<string, string>();
  for (const s of sources) for (const id of s.profiles) source.set(id, s.id);
  const owner = (p: Profile) =>
    source.get(p.id) || (archived.has(p.id) ? "archive" : "local");
  const needle = query.trim().toLowerCase();
  const total = new Map<string, number>();
  for (const profile of state.profiles) {
    const key = owner(profile);
    total.set(key, (total.get(key) || 0) + 1);
  }
  if (!total.has(scope)) scope = "";
  const current = new Set(state.profiles.map((p) => p.id));
  for (const id of results.keys()) if (!current.has(id)) results.delete(id);
  const measurable = state.profiles.filter((p) => {
    const key = owner(p);
    return (
      !excluded.has(p.id) &&
      (!scope || scope === key) &&
      (!onlyFavorites || favorites.has(p.id)) &&
      (!needle ||
        `${p.name} ${p.host} ${p.protocol} ${p.security} ${p.transport} ${groups.get(key)}`
          .toLowerCase()
          .includes(needle))
    );
  });
  const latency = (p: Profile) => results.get(p.id)?.latency ?? Infinity;
  const sort = experiencePreferences().serverSort;
  if (sort === "name") measurable.sort((a, b) => a.name.localeCompare(b.name, currentLanguage(), { numeric: true }));
  if (sort === "latency") measurable.sort((a, b) => latency(a) - latency(b));
  const visible = measurable.filter(
    (p) =>
      !state.serverFilter?.hideUnavailable ||
      modeOf(state) === "tcp" ||
      batch?.ids.has(p.id) ||
      !Object.hasOwn(checkErrors, results.get(p.id)?.code || ""),
  );
  return {
    groups,
    owner,
    total,
    favorites,
    archived,
    excluded,
    measurable,
    visible,
  };
}

// Same bands as Android's LatencyBand.kt. Use only a measured, matching probe.
function latencyTone(ms?: number) {
  return ms === undefined ? "" : ms < 150 ? "good" : ms <= 400 ? "medium" : "poor";
}
export function lastProbe(state: Snapshot, id: string) {
  const result = results.get(id);
  if (!result || result.latency === undefined || result.mode !== modeOf(state) ||
      probeKey(state) !== probeOptionsKey) return;
  const age = Date.now() - result.at;
  if (age < 0 || age > reuseMs(state)) return;
  return {
    ms: result.latency,
    tone: latencyTone(result.latency),
    description: describe(result) + " · " + new Date(result.at).toLocaleString(currentLanguage()),
  };
}

export function profileTags(p: Profile) {
  const security = p.security === "Без TLS" ? t("Без TLS", "No TLS") : p.security;
  return `<span class="tags"><span data-protocol="${esc(p.protocol)}">${esc(p.protocol)}</span><span>${esc(p.transport)}</span><span data-security="${esc(p.security)}">${esc(security)}</span></span>`;
}

type Context = { busy: boolean; active: boolean; subscriptions: string };
export function serverListHtml(state: Snapshot, context: Context) {
  const {
    groups,
    owner,
    total,
    favorites,
    archived,
    excluded,
    measurable,
    visible,
  } = list(state);
  const filter = state.serverFilter || defaults;
  const locked = context.busy || !!batch || savingFilter;
  const { serverSort: sort, detailedIcons } = experiencePreferences();
  const activeRules = filter.keywords.filter((k) => k.enabled).length;
  function row(p: Profile) {
    const id = esc(p.id);
    const result = results.get(p.id);
    const timestamp = result
      ? new Date(result.at).toLocaleString(currentLanguage())
      : "";
    return `<article class="server-row ${p.id === state.selected ? "chosen" : ""}" data-server-id="${id}">
      <div class="server-symbol">${icon("node")}</div>
      <div class="server-info">
        <h3 dir="auto">${esc(p.name)}</h3>
        <p><bdi>${esc(p.host)}:${p.port}</bdi> · <bdi translate="no">${esc(groups.get(owner(p))!)}</bdi></p>
        ${profileTags(p)}
        ${result && result.latency === undefined && detailedIcons
          ? `<details class="probe-result"><summary aria-label="${t("Показать причину ошибки проверки", "Show probe failure reason")}" title="${esc(timestamp)}">ⓘ</summary><span translate="no">${esc(describe(result))}</span></details>`
          : `<span class="probe-result" data-latency="${latencyTone(result?.latency)}" role="status" title="${esc(timestamp)}">${result && result.latency === undefined ? "—" : esc(describe(result))}</span>`}
      </div>
      <div class="server-row-actions">
        <button class="button subtle" data-favorite="${id}" aria-pressed="${favorites.has(p.id)}" aria-label="${favorites.has(p.id) ? "Убрать из избранного" : "В избранное"}">${favorites.has(p.id) ? "★" : "☆"}</button>
        <button class="button subtle" data-probe="${id}" ${disabled(locked)}>${batch?.ids.has(p.id) ? t("Проверяем…", "Checking…") : t("Проверить сервер", "Check server")}</button>
        <button class="button subtle" data-select="${id}" ${disabled(context.busy || context.active || !!batch?.saving)}>${p.id === state.selected ? "Выбран" : "Выбрать"}</button>
        <button class="button subtle" data-server-actions="${id}" aria-label="${t("Действия с сервером", "Server actions")}" aria-haspopup="dialog">•••</button>
      </div>
    </article>`;
  }
  const measurableSources = new Set(measurable.map(owner));
  const bySource = new Map<string, Profile[]>();
  for (const p of visible) {
    const key = owner(p);
    if (!bySource.has(key)) bySource.set(key, []);
    bySource.get(key)!.push(p);
  }
  const sections = Array.from(groups, ([key, name]) => {
    const items = bySource.get(key) || [];
    if (!measurableSources.has(key)) return "";
    return `<section class="server-group">
      <div class="server-group-bar"><h2><bdi translate="no">${esc(name)}</bdi> <small>${items.length} / ${total.get(key)}</small></h2>
      <button class="button subtle" data-probe-group="${esc(key)}" ${disabled(locked)}>${t("Проверить группу", "Check group")}</button></div>
      <div class="server-list">${items.map(row).join("")}</div></section>`;
  }).join("");
  const hiddenCount = measurable.length - visible.length;
  const primaryHidden =
    state.selected &&
    (excluded.has(state.selected) || archived.has(state.selected));
  return `<div class="library-toolbar server-toolbar">
      <label class="search-box">${icon("search")}<span class="visually-hidden">Поиск</span> <input id="server-search" aria-keyshortcuts="Control+f" type="search" value="${esc(query)}" placeholder="${t("Название, адрес или протокол", "Name, address or protocol")}"></label>
      <label><span class="visually-hidden">${t("Группа", "Group")}</span> <select id="server-scope"><option value="">${t("Все группы", "All groups")}</option>${Array.from(groups, ([key, name]) => (total.has(key) ? `<option translate="no" value="${esc(key)}" ${scope === key ? "selected" : ""}>${esc(name)}</option>` : "")).join("")}</select></label>
      <label><span class="visually-hidden">Сортировка</span> <select id="server-sort">${[
        ["source", "По подписке"],
        ["name", "По названию"],
        ["latency", "По задержке"],
      ]
        .map(
          ([key, title]) =>
            `<option value="${key}" ${sort === key ? "selected" : ""}>${title}</option>`,
        )
        .join("")}</select></label>
      <div class="filter-bar"><label class="pill-filter"><input id="favorites-only" type="checkbox" ${checked(onlyFavorites)}> Избранное</label>
      <label class="pill-filter"><input id="hide-unavailable" type="checkbox" ${checked(filter.hideUnavailable)} ${disabled(locked)}> ${t("Скрыть недоступные", "Hide unavailable")}</label>
      <button class="button subtle" data-edit-filter ${disabled(locked)}>${icon("filter")}${t("Фильтр по названию", "Name filter")} · ${activeRules}</button></div>
    </div>
    ${context.subscriptions}
    <div class="server-group-bar">
      <strong data-visible-count aria-live="polite">${t("Показано", "Showing")} ${visible.length} / ${state.profiles.length}</strong>
      <div class="library-buttons">
        ${
          batch
            ? `<span data-probe-progress aria-live="polite">${batch.done} / ${batch.total}</span>
        <button class="button" data-probe-cancel ${disabled(batch.cancelled || batch.saving)}>${batch.cancelled ? t("Отменяем…", "Cancelling…") : t("Отменить проверку", "Cancel checks")}</button>`
            : ""
        }
        <button class="button subtle" data-probe-all ${disabled(locked || !measurable.length)}>Проверить видимые</button>
        <button class="button subtle" data-probe-auto ${disabled(locked || context.active || modeOf(state) === "tcp" || !measurable.some((p) => !archived.has(p.id)))}>${t("Проверить и выбрать быстрый", "Check and pick fastest")}</button>
      </div>
    </div>
    ${hiddenCount ? `<p class="muted">${t("Повторная проверка также охватит скрытые из-за ошибок серверы", "Checks also retry servers hidden after failures")} · ${hiddenCount}</p>` : ""}
    ${primaryHidden && (state.settings?.autoConnect || state.settings?.failover) ? `<p class="muted">${t("Для автоподключения и автопереключения выберите сервер вне архива, подходящий под фильтр.", "For auto-connect and failover, select a non-archived server that matches your filter.")}</p>` : ""}
    ${notice ? `<p class="muted" aria-live="polite" data-check-notice>${esc(notice)}</p>` : ""}
    ${state.profiles.length ? sections || '<p class="muted">Ничего не найдено.</p>' : '<div class="empty-state"><h2>Нет серверов</h2><p>Добавьте ссылку сервера или подписку провайдера.</p><button class="button" data-import>Добавить первый сервер</button></div>'}
    <dialog id="server-filter" aria-labelledby="filter-title"></dialog>`;
}

export function clearMeasurement(id: string) {
  results.delete(id);
  if (batch?.ids.has(id)) batch.cancelled = true;
}

function editFilter(
  dialog: HTMLDialogElement,
  current: ServerFilter,
  save: (next: ServerFilter) => Promise<void>,
) {
  const draft = structuredClone(current);
  dialog.innerHTML = `<h2 id="filter-title">${t("Фильтр по названию", "Name filter")}</h2>
    <p class="dialog-help">${t(
      "Сравниваем названия без учёта регистра. Достаточно одного совпадения. Фильтр влияет на автовыбор и на резервные серверы при следующем подключении.",
      "Matches any enabled keyword, ignoring case. Applies to automatic selection and to failover candidates on the next connection.",
    )}</p>
    <label>${t("Режим", "Mode")} <select id="keyword-mode">
      <option value="exclude">${t("Исключить совпадения", "Exclude matches")}</option>
      <option value="only">${t("Только совпадения", "Only matches")}</option>
    </select></label>
    <form class="keyword-add"><input aria-label="${t("Ключевое слово", "Keyword")}" placeholder="${t("Ключевое слово", "Keyword")}" maxlength="64" required autocomplete="off" spellcheck="false">
      <button class="button subtle" type="submit">${t("Добавить", "Add")}</button></form>
    <div class="server-keywords"></div>
    <p class="dialog-error" role="alert"></p>
    <div class="dialog-actions"><button class="button subtle" data-cancel-filter>Отмена</button><button class="button" data-save-filter>Сохранить</button></div>`;
  const mode = dialog.querySelector("select")!;
  mode.value = draft.mode;
  mode.onchange = () => {
    draft.mode = mode.value === "only" ? "only" : "exclude";
  };
  const form = dialog.querySelector("form")!;
  const input = form.querySelector("input")!;
  const rows = dialog.querySelector<HTMLDivElement>(".server-keywords")!;
  const warning = dialog.querySelector<HTMLElement>(".dialog-error")!;
  const paint = () => {
    rows.innerHTML = draft.keywords
      .map(
        (k, i) =>
          `<div><label><input type="checkbox" data-enable-term="${i}" ${checked(k.enabled)}><bdi translate="no">${esc(k.text)}</bdi></label><button class="delete" data-remove-term="${i}">Удалить</button></div>`,
      )
      .join("");
    rows.querySelectorAll<HTMLInputElement>("input").forEach(
      (el, i) =>
        (el.onchange = () => {
          draft.keywords[i].enabled = el.checked;
        }),
    );
    rows.querySelectorAll<HTMLButtonElement>("button").forEach(
      (el, i) =>
        (el.onclick = () => {
          draft.keywords.splice(i, 1);
          warning.textContent = "";
          paint();
          input.focus();
        }),
    );
  };
  paint();
  function add() {
    const text = input.value.trim().replace(/\s+/g, " ");
    if (!text) return;
    const existing = draft.keywords.find(
      (k) => k.text.toLowerCase() === text.toLowerCase(),
    );
    if (existing) existing.enabled = true;
    else if (draft.keywords.length >= 50) {
      warning.textContent = t(
        "Допустимо до 50 слов.",
        "The limit is 50 keywords.",
      );
      input.focus();
      return;
    } else draft.keywords.push({ text, enabled: true });
    input.value = "";
    input.focus();
    warning.textContent = "";
    paint();
  }
  form.onsubmit = (e) => {
    e.preventDefault();
    add();
  };
  dialog.querySelector<HTMLButtonElement>("[data-cancel-filter]")!.onclick =
    () => dialog.close();
  dialog.querySelector<HTMLButtonElement>("[data-save-filter]")!.onclick =
    async () => {
      if (input.value.trim()) add();
      if (input.value.trim()) return;
      if (savingFilter) return;
      await save(draft);
    };
  dialog.oncancel = (event) => {
    if (savingFilter) event.preventDefault();
  };
  dialog.showModal();
  input.focus();
}

type Render = () => void;
type Update = (next: Snapshot) => void;
async function check(id: string, mode: ProbeMode): Promise<Measurement> {
  try {
    const r = await probe(id);
    if (
      r.profileId === id &&
      (r.mode ?? "full") === mode &&
      Number.isSafeInteger(r.latencyMs) &&
      r.latencyMs >= 0
    )
      return { at: Date.now(), mode, latency: r.latencyMs };
  } catch (e) {
    if (e && typeof e === "object" && "code" in e && typeof e.code === "string")
      return { at: Date.now(), mode, code: e.code };
  }
  return { at: Date.now(), mode, code: "error" };
}

function repaint(root: HTMLElement, render: Render) {
  if (!root.querySelector("#server-search")) return;
  const dialog = root.querySelector("dialog[open]");
  if (dialog) {
    dialog.addEventListener(
      "close",
      () => {
        if (dialog.isConnected) repaint(root, render);
      },
      { once: true },
    );
    return;
  }
  const focused = document.activeElement;
  const cursor =
    focused instanceof HTMLInputElement ? focused.selectionStart : null;
  render();
  if (focused instanceof HTMLElement && focused.id) {
    const next = document.getElementById(focused.id);
    next?.focus({ preventScroll: true });
    if (next instanceof HTMLInputElement && cursor !== null)
      next.setSelectionRange(cursor, cursor);
  }
}

export function bindServerList(
  root: HTMLElement,
  state: Snapshot,
  render: Render,
  update: Update,
  canSelect: () => boolean,
  failure: (e: unknown) => void,
) {
  const search = root.querySelector<HTMLInputElement>("#server-search");
  if (
    batch &&
    (!search || batch.snapshot !== state || (batch.auto && !canSelect()))
  )
    batch.cancelled = true;
  if (!search) return;
  const select = root.querySelector<HTMLSelectElement>("#server-sort")!;
  const group = root.querySelector<HTMLSelectElement>("#server-scope")!;
  const favorites = root.querySelector<HTMLInputElement>("#favorites-only")!;
  const hide = root.querySelector<HTMLInputElement>("#hide-unavailable")!;
  const filter = state.serverFilter || defaults;
  const button = (selector: string) =>
    root.querySelector<HTMLButtonElement>(selector)!;
  const changed = () => {
    notice = "";
    if (batch?.auto) batch.cancelled = true;
    repaint(root, render);
  };
  search.oninput = () => {
    query = search.value;
    changed();
  };
  select.onchange = () => {
    try {
      saveExperience({ serverSort: select.value as ServerSort });
      changed();
    } catch {
      select.value = experiencePreferences().serverSort;
      failure(t("Не удалось сохранить сортировку", "Could not save server order"));
    }
  };
  group.onchange = () => {
    scope = group.value;
    changed();
  };
  favorites.onchange = () => {
    onlyFavorites = favorites.checked;
    changed();
  };
  const saveFilter = async (input: ServerFilter) => {
    if (savingFilter) return;
    savingFilter = true;
    root
      .querySelectorAll<
        HTMLButtonElement | HTMLInputElement | HTMLSelectElement
      >(
        "#server-filter button, #server-filter input, #server-filter select, [data-edit-filter], #hide-unavailable",
      )
      .forEach((el) => {
        el.disabled = true;
      });
    try {
      const next = await call("save_server_filter", { input });
      notice = "";
      savingFilter = false;
      update(next);
    } catch (e) {
      savingFilter = false;
      failure(e);
    }
  };
  hide.onchange = () => {
    void saveFilter({ ...filter, hideUnavailable: hide.checked });
  };
  button("[data-edit-filter]").onclick = () =>
    editFilter(
      root.querySelector<HTMLDialogElement>("#server-filter")!,
      filter,
      saveFilter,
    );
  const cancel = button("[data-probe-cancel]");
  if (cancel)
    cancel.onclick = () => {
      if (!batch || batch.saving) return;
      batch.cancelled = true;
      cancel.disabled = true;
      cancel.textContent = t("Отменяем…", "Cancelling…");
    };
  async function run(ids: string[], auto = false) {
    if (batch || savingFilter || !ids.length || (auto && (!canSelect() || modeOf(state) === "tcp"))) return;
    syncProbeOptions(state);
    const mode = modeOf(state);
    const cached = auto ? freshWinner(ids, state) : undefined;
    notice = "";
    const job: Batch = {
      snapshot: state,
      total: ids.length,
      done: 0,
      ids: new Set(),
      cancelled: false,
      auto,
      saving: false,
    };
    batch = job;
    repaint(root, render);
    const answered: { id: string; ms: number; at: number }[] = [];
    const measure = async (id: string) => {
      job.ids.add(id);
      const btn = root.querySelector<HTMLButtonElement>(
        `[data-probe="${CSS.escape(id)}"]`,
      );
      if (btn) btn.textContent = t("Проверяем…", "Checking…");
      const result = await check(id, mode);
      job.ids.delete(id);
      // The service finishes its bounded in-flight request. Do not overwrite
      // the previous measurement when cancellation arrived in the meantime.
      if (job.cancelled) return;
      results.set(id, result);
      if (result.latency !== undefined)
        answered.push({ id, ms: result.latency, at: result.at });
      if (btn) btn.textContent = t("Проверить сервер", "Check server");
      const label = btn
        ?.closest(".server-row")
        ?.querySelector<HTMLElement>(".probe-result");
      if (label) {
        label.textContent = describe(result);
        label.dataset.latency = latencyTone(result.latency);
        label.title = new Date(result.at).toLocaleString(currentLanguage());
      }
      job.done++;
      const progress = root.querySelector("[data-probe-progress]");
      if (progress) progress.textContent = `${job.done} / ${job.total}`;
      return result;
    };
    let next: Snapshot | undefined;
    try {
      if (!cached) {
        let cursor = 0;
        const workers = Math.max(1, Math.min(4, state.settings?.probeParallel ?? 1, ids.length));
        await Promise.all(Array.from({ length: workers }, async () => {
          while (!job.cancelled && cursor < ids.length) {
            await measure(ids[cursor++]);
          }
        }));
      }
      if (auto && !job.cancelled) {
        const best = answered.sort((a, b) => a.ms - b.ms || ids.indexOf(a.id) - ids.indexOf(b.id))[0];
        // Reconfirm a stale winner of a long batch. Never pick an old
        // successful measurement after a failed or cancelled check.
        let winner = cached ?? best?.id;
        if (best && Date.now() - best.at > reuseMs(state)) {
          job.total++;
          if ((await measure(best.id))?.latency === undefined) winner = "";
        }
        if (
          !job.cancelled &&
          winner &&
          canSelect() &&
          !root.querySelector("dialog[open]")
        ) {
          job.saving = true;
          const stop = button("[data-probe-cancel]");
          if (stop) stop.disabled = true;
          next = await call("select_server", { id: winner, automatic: true });
          const selected = next.profiles.find((p) => p.id === winner);
          if (selected)
            notice = `${t("Выбран", "Selected")} · ${selected.name}`;
        } else notice = t("Новый сервер не выбран.", "No new server selected.");
      }
      if (job.cancelled)
        notice = t(
          "Проверка отменена. Завершённые результаты сохранены.",
          "Checks cancelled. Completed results were kept.",
        );
    } catch (e) {
      failure(e);
    } finally {
      batch = undefined;
      if (next) update(next);
      else repaint(root, render);
    }
  }
  root
    .querySelectorAll<HTMLButtonElement>("[data-probe]")
    .forEach((b) => (b.onclick = () => void run([b.dataset.probe!])));
  button("[data-probe-all]").onclick = () =>
    void run(list(state).measurable.map((p) => p.id));
  button("[data-probe-auto]").onclick = () => {
    const { measurable, archived } = list(state);
    void run(
      measurable.filter((p) => !archived.has(p.id)).map((p) => p.id),
      true,
    );
  };
  root.querySelectorAll<HTMLButtonElement>("[data-probe-group]").forEach(
    (b) =>
      (b.onclick = () => {
        const { owner, measurable } = list(state);
        void run(
          measurable
            .filter((p) => owner(p) === b.dataset.probeGroup)
            .map((p) => p.id),
        );
      }),
  );
}
