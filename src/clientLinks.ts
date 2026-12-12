import { invoke } from "@tauri-apps/api/core";
import { native, type Snapshot } from "./api";

type SubscriptionPreview = {
  kind: "subscription";
  origin: string;
  name: string;
};
type Preview = {
  token: string;
  summary: SubscriptionPreview | { kind: "servers"; endpoints: string[] };
};
type Confirmed = { snapshot: Snapshot; subscription: string | null };

// Only select a dialog here. Parsing, destination checks, staged credentials
// and permission validation all stay in Rust.
export const isClientLink = (text: string) =>
  native &&
  /^(moth|v2rayng|happ|hiddify|sing-box):\/\//i.test(text.trimStart());

export const confirmClientLink = (token: string, input: object | null) =>
  invoke<Confirmed>("confirm_client_link", { token, input });

export function discardClientLink(token: string | null) {
  if (token) void invoke("discard_client_link", { token }).catch(() => {});
}

export function clientServerDialog() {
  return (
    '<dialog id="client-servers" aria-labelledby="client-servers-title">' +
    '<h2 id="client-servers-title">Подтвердите импорт серверов</h2>' +
    '<p class="dialog-help">Проверьте адреса. VPN не подключится автоматически.</p>' +
    '<ol class="clash-preview-list" translate="no"></ol>' +
    '<p class="dialog-error" role="alert"></p>' +
    '<div class="dialog-actions"><button class="button subtle" data-cancel>Отмена</button>' +
    '<button class="button" data-confirm>Добавить серверы</button></div></dialog>'
  );
}

export function bindClientLinks(
  root: HTMLElement,
  reviewSource: (
    token: string,
    summary: SubscriptionPreview,
    fromSource: boolean,
  ) => void,
  update: (next: Snapshot) => void,
) {
  const dialog = root.querySelector<HTMLDialogElement>("#client-servers")!;
  const confirm = dialog.querySelector<HTMLButtonElement>("[data-confirm]")!;
  const cancel = dialog.querySelector<HTMLButtonElement>("[data-cancel]")!;
  const list = dialog.querySelector("ol")!;
  const issue = dialog.querySelector(".dialog-error")!;
  let token: string | null = null;
  cancel.onclick = () => dialog.close();
  dialog.oncancel = (e) => {
    if (confirm.disabled) e.preventDefault();
  };
  dialog.onclose = () => {
    discardClientLink(token);
    token = null;
    list.replaceChildren();
    issue.textContent = "";
  };
  confirm.onclick = async () => {
    if (!token || confirm.disabled) return;
    confirm.disabled = cancel.disabled = true;
    try {
      const result = await confirmClientLink(token, null);
      token = null;
      dialog.close();
      update(result.snapshot);
    } catch (e) {
      issue.textContent = String(e);
    } finally {
      confirm.disabled = cancel.disabled = false;
    }
  };

  return async function previewClientLink(
    previous: HTMLDialogElement,
    field: HTMLInputElement | HTMLTextAreaElement,
  ) {
    const text = field.value;
    let cancelled = false;
    const cancelPreview = () => {
      cancelled = true;
    };
    previous.addEventListener("close", cancelPreview);
    field.addEventListener("input", cancelPreview);
    const current = () =>
      !cancelled &&
      previous.isConnected &&
      previous.open &&
      field.value === text;
    try {
      const preview = await invoke<Preview>("preview_client_link", { text });
      // A late preview must not reopen an abandoned dialog or supersede edits.
      if (!current()) {
        discardClientLink(preview.token);
        return;
      }
      field.value = "";
      if (preview.summary.kind === "subscription") {
        const fromSource = previous.id === "source-dialog";
        if (!fromSource) previous.close();
        reviewSource(preview.token, preview.summary, fromSource);
      } else {
        token = preview.token;
        list.replaceChildren(
          ...preview.summary.endpoints.map((endpoint) => {
            const item = document.createElement("li");
            item.textContent = endpoint;
            return item;
          }),
        );
        previous.close();
        dialog.showModal();
      }
    } catch (error) {
      if (current()) throw error;
    } finally {
      previous.removeEventListener("close", cancelPreview);
      field.removeEventListener("input", cancelPreview);
    }
  };
}
