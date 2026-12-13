import {
  bindClientLinks,
  clientServerDialog,
  confirmClientLink,
  discardClientLink,
  isClientLink,
} from "./clientLinks";
import { call, type Snapshot } from "./api";
import { bindProvider, setupSourceAgent, providerDialogs, sourcePreview, subscriptionStats } from "./provider";
import { serverListHtml } from "./serverList";

const escape = (s: string) =>
  s.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
const pendingRefresh = new Set<string>();
type Context = {
  busy: boolean;
  active: boolean;
  icon: string;
};

export function libraryHtml(state: Snapshot, context: Context): string {
  const sources = state.subscriptions || [];
  return `<div class="page-heading"><div><p class="eyebrow">ПРОФИЛИ</p><h1>Серверы</h1><p class="muted">Ссылки серверов и подписки провайдеров</p></div><div class="library-buttons"><button class="button" data-import>Добавить сервер</button><button class="button" data-source-add>Добавить подписку</button><button class="button subtle" data-hwid>HWID устройства</button></div></div>
  <section class="subscription-list" aria-label="Подписки">${sources.map((s) => `<article class="settings-card"><div class="card-top"><h2>${escape(s.name)}</h2><div class="library-buttons"><button class="button subtle" data-source-refresh="${s.id}" ${context.busy || pendingRefresh.size ? "disabled" : ""}>${pendingRefresh.has(s.id) ? "Обновляем…" : "Обновить"}</button><button class="button subtle" data-source-clash="${s.id}">Clash YAML</button><button class="button subtle" data-source-edit="${s.id}">Изменить</button><button class="delete" data-source-delete="${s.id}" ${context.active && s.profiles.includes(state.selected || "") ? "disabled" : ""}>Удалить</button></div></div>${subscriptionStats(s,state)}${s.lastError ? `<p class="error" role="alert">${escape(s.lastError)}</p>` : ""}</article>`).join("")}</section>
  ${serverListHtml(state, context)}
  ${providerDialogs(state)}
  <dialog id="source-delete"><form method="dialog"><h2>Удалить подписку и её серверы?</h2><p>У провайдера подписка продолжит действовать.</p><div class="dialog-actions"><button value="cancel" class="button subtle">Отмена</button><button value="delete" class="button">Удалить</button></div></form></dialog>`;
}
// Available from Home as well as Servers for client-link review.
export function importReviewDialogs() {
  return (
    clientServerDialog() +
    `<dialog id="source-dialog" aria-labelledby="source-title"><form id="source-form"><h2 id="source-title">Подписка</h2>
  <div data-review hidden><p>Проверьте адрес провайдера:</p><strong dir="ltr" translate="no"></strong>
  <p class="dialog-help">После подтверждения Moth сохранит подписку и запросит список серверов.</p></div><label>Название<input name="name" required maxlength="80" autocomplete="off"></label><div data-manual><label>Ссылка подписки<input name="url" type="password" autocomplete="off" spellcheck="false" placeholder="https://… · moth://… · v2rayng://… · happ://… · hiddify://… · sing-box://…"></label><p class="muted">Ссылка хранится в защищённом хранилище. При редактировании оставьте поле пустым, чтобы сохранить прежнюю.</p><label><input type="checkbox" name="allowHttp"> Разрешить HTTP: секретная ссылка и ответ передаются без шифрования</label></div><label><input type="checkbox" name="sendHwid"> Отправлять HWID этому провайдеру</label><label><input type="checkbox" name="sendDeviceInfo"> Также отправлять сведения об ОС и типе устройства</label><p class="muted">Данные устройства отправляются только по HTTPS в пределах исходного origin. Лимиты и регистрацию устройства определяет провайдер.</p>${sourcePreview()}<label>Обновление<select name="refreshHours"><option value="0">Вручную</option><option value="6">Каждые 6 часов</option><option value="12">Каждые 12 часов</option><option value="24">Раз в сутки</option></select></label><label><input type="checkbox" name="vpnOnly"> Обновлять только через мой активный VPN</label><p class="dialog-error" role="alert"></p><div class="dialog-actions"><button type="button" data-source-close class="button subtle">Отмена</button><button type="submit" class="button">Сохранить</button></div></form></dialog>`
  );
}

export function bindLibrary(
  root: HTMLElement,
  state: Snapshot,
  update: (next: Snapshot) => void,
  rerender: () => void,
  failure: (e: unknown) => void,
  afterImport: (next: Snapshot) => void,
) {
  const dialog = root.querySelector<HTMLDialogElement>("#source-dialog")!;
  const form = dialog.querySelector<HTMLFormElement>("form")!;
  const review = dialog.querySelector<HTMLElement>("[data-review]")!;
  const manual = dialog.querySelector<HTMLElement>("[data-manual]")!;
  const submit = form.querySelector<HTMLButtonElement>("[type=submit]")!;
  const cancel = form.querySelector<HTMLButtonElement>("[data-source-close]")!;
  let editing: string | null = null;
  let token: string | null = null;
  let saving = false;
  const field = (name: string) =>
    form.elements.namedItem(name) as HTMLInputElement;
  let updateHeaders = () => {};
  function showReview(enabled: boolean) {
    review.hidden = !enabled;
    manual.hidden = enabled;
    field("name").required = true;
    field("url").required = !editing && !enabled;
    updateHeaders();
    submit.textContent = enabled ? "Сохранить и обновить" : "Сохранить";
  }
  const open = (id: string | null) => {
    editing = id;
    form.reset();
    const s = (state.subscriptions || []).find((s) => s.id === id);
    if (s) {
      for (const key of ["name", "userAgent", "refreshHours"] as const)
        field(key).value = String(s[key]);
      for (const key of [
        "sendHwid",
        "sendDeviceInfo",
        "vpnOnly",
        "allowHttp",
      ] as const)
        field(key).checked = s[key];
    }
    updateHeaders = setupSourceAgent(form,state,s);
    showReview(false);
    dialog.showModal();
  };
  const add = root.querySelector<HTMLButtonElement>("[data-source-add]");
  if (add) add.onclick = () => open(null);
  const previewClientLink = bindClientLinks(
    root,
    (nextToken, summary, fromSource) => {
      if (!fromSource) open(null);
      token = nextToken;
      review.querySelector("strong")!.textContent = summary.origin;
      field("name").value = field("name").value.trim() || summary.name;
      // The destination was hidden in the wrapper. Ask for device consent
      // only after the actual HTTPS origin is visible.
      for (const key of ["sendHwid", "sendDeviceInfo", "allowHttp"])
        field(key).checked = false;
      showReview(true);
      dialog.querySelector(".dialog-error")!.textContent = "";
      field("name").focus();
      dialog.scrollTop = 0;
    },
    afterImport,
  );
  field("url").oninput = () => {
    updateHeaders();
    const wrapped = !editing && isClientLink(field("url").value);
    field("name").required = !wrapped;
    submit.textContent = wrapped ? "Предпросмотр" : "Сохранить";
  };
  root
    .querySelectorAll<HTMLButtonElement>("[data-source-edit]")
    .forEach((b) => (b.onclick = () => open(b.dataset.sourceEdit!)));
  cancel.onclick = () => dialog.close();
  dialog.oncancel = (e) => {
    if (saving) e.preventDefault();
  };
  dialog.onclose = () => {
    discardClientLink(token);
    token = null;
    review.querySelector("strong")!.textContent = "";
    form.reset();
    dialog.querySelector(".dialog-error")!.textContent = "";
    editing = null;
  };
  const refresh = async (id: string) => {
    pendingRefresh.add(id);
    rerender();
    try {
      update(await call("refresh_subscription", { id }));
    } catch (error) {
      try {
        update(await call("get_snapshot"));
      } catch {
        /* Existing error is sufficient. */
      }
      failure(error);
    } finally {
      pendingRefresh.delete(id);
      rerender();
    }
  };
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (submit.disabled) return;
    if (!token && isClientLink(field("url").value)) {
      if (editing) {
        dialog.querySelector(".dialog-error")!.textContent =
          "Для ссылки импорта добавьте новую подписку";
        return;
      }
      submit.disabled = true;
      try {
        await previewClientLink(dialog, field("url"));
      } catch (e) {
        dialog.querySelector(".dialog-error")!.textContent = String(e);
      } finally {
        submit.disabled = false;
      }
      return;
    }
    const input = {
      id: editing,
      name: field("name").value,
      url: field("url").value,
      userAgent: field("userAgent").value,
      refreshHours: Number(field("refreshHours").value),
      sendHwid: field("sendHwid").checked,
      sendDeviceInfo: field("sendDeviceInfo").checked,
      vpnOnly: field("vpnOnly").checked,
      allowHttp: field("allowHttp").checked,
    };
    saving = submit.disabled = cancel.disabled = true;
    try {
      if (token) {
        const result = await confirmClientLink(token, input);
        token = null;
        dialog.close();
        afterImport(result.snapshot);
        if (result.subscription) void refresh(result.subscription);
        return;
      }
      const next = await call("save_subscription", { input });
      const created = !input.id
        ? next.subscriptions?.find(
            (s) => !(state.subscriptions || []).some((old) => old.id === s.id),
          )?.id
        : undefined;
      dialog.close();
      update(next);
      if (created) void refresh(created);
    } catch (e) {
      dialog.querySelector(".dialog-error")!.textContent = String(e);
    } finally {
      saving = submit.disabled = cancel.disabled = false;
    }
  };
  bindProvider(root, state, update);
  if (!root.querySelector("#server-search")) return previewClientLink;
  root.querySelectorAll<HTMLButtonElement>("[data-favorite]").forEach(
    (b) =>
      (b.onclick = () => {
        void call("toggle_favorite", { id: b.dataset.favorite })
          .then(update)
          .catch(failure);
      }),
  );
  root.querySelectorAll<HTMLButtonElement>("[data-source-refresh]").forEach(
    (b) =>
      (b.onclick = () => {
        void refresh(b.dataset.sourceRefresh!);
      }),
  );
  const deletion = root.querySelector<HTMLDialogElement>("#source-delete")!;
  let removing: string | null = null;
  root.querySelectorAll<HTMLButtonElement>("[data-source-delete]").forEach(
    (b) =>
      (b.onclick = () => {
        removing = b.dataset.sourceDelete!;
        deletion.showModal();
      }),
  );
  deletion.onclose = () => {
    const id = removing;
    removing = null;
    if (id && deletion.returnValue === "delete")
      void call("delete_subscription", { id }).then(update).catch(failure);
  };
  return previewClientLink;
}
