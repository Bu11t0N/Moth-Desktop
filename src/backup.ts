import { invoke } from "@tauri-apps/api/core";
import { native, type Snapshot } from "./api";
import { currentLanguage, translate } from "./preferences";

type Preview = {
  token: string;
  summary: {
    format: "desktop" | "android";
    appVersion: string | null;
    encrypted: boolean;
    servers: number;
    localServers: number;
    subscriptions: number;
    vpnOnlySubscriptions: number;
    favorites: number;
    rules: number;
    warnings: string[];
  };
};
const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const message = (error: unknown) =>
  translate(error instanceof Error ? error.message : String(error));
let undoToken: string | null = null;
export function backupHtml(): string {
  return `<article class="settings-card"><h2>Резервные копии и перенос Android</h2>
  <p class="muted">В копии есть ссылки и пароли серверов. Экспорт зашифрован. Перед восстановлением отключите VPN.</p>
  <form id="backup-form" class="network-form"><label>Пароль резервной копии<input name="backupPassword" type="password" maxlength="1024" autocomplete="new-password"></label>
  <label>Повторите пароль для экспорта<input name="backupPasswordAgain" type="password" maxlength="1024" autocomplete="new-password"></label>
  <button class="button subtle" type="button" data-backup-export>Скачать зашифрованную копию</button>
  <label>Копия Desktop или Android<input name="backupFile" type="file" accept=".json,application/json"></label>
  <button class="button subtle" type="submit">Предварительный просмотр</button>
  <p role="status" data-backup-status></p><p role="alert" data-backup-error></p></form>
  <button class="button subtle" data-backup-undo ${undoToken ? "" : "disabled"}>Отменить восстановление</button>
  <p class="muted">Отмена доступна 10 минут в этом сеансе, пока библиотека не изменилась.</p>
  <dialog id="backup-preview" aria-labelledby="backup-title"><h2 id="backup-title">Подтверждение восстановления</h2><p data-backup-format></p><p data-backup-counts></p><div data-backup-warnings></div>
  <label><input type="checkbox" data-backup-replace> Заменить текущую библиотеку и настройки</label>
  <p class="muted">По умолчанию серверы, подписки и избранное объединяются. Текущие настройки остаются.</p>
  <p role="status" data-backup-replace-warning hidden>Замена удалит текущие серверы, подписки и правила, которых нет в копии.</p>
  <p role="alert" data-restore-error></p><div class="dialog-actions"><button class="button subtle" data-backup-cancel>Отмена</button><button class="button primary" data-backup-confirm>Восстановить</button></div></dialog></article>`;
}

export function bindBackup(
  root: HTMLElement,
  update: (next: Snapshot) => void,
): void {
  const form = root.querySelector<HTMLFormElement>("#backup-form");
  if (!form) return;
  const password = form.elements.namedItem(
    "backupPassword",
  ) as HTMLInputElement;
  const passwordAgain = form.elements.namedItem("backupPasswordAgain") as HTMLInputElement;
  const file = form.elements.namedItem("backupFile") as HTMLInputElement;
  const error = root.querySelector<HTMLElement>("[data-backup-error]")!;
  const status = root.querySelector<HTMLElement>("[data-backup-status]")!;
  const dialog = root.querySelector<HTMLDialogElement>("#backup-preview")!;
  const replace = dialog.querySelector<HTMLInputElement>("[data-backup-replace]")!;
  const replaceWarning = dialog.querySelector<HTMLElement>("[data-backup-replace-warning]")!;
  const cancel = dialog.querySelector<HTMLButtonElement>("[data-backup-cancel]")!;
  const confirm = dialog.querySelector<HTMLButtonElement>("[data-backup-confirm]")!;
  const restoreError = dialog.querySelector<HTMLElement>("[data-restore-error]")!;
  let preview: Preview | null = null;
  let busy = false;
  const discard = (token: string) => {
    if (native) void invoke("discard_backup", { token }).catch(() => {});
  };
  const operation = async (action: () => Promise<void>) => {
    if (busy) return;
    busy = true;
    error.textContent = "";
    status.textContent = translate("Обработка резервной копии…");
    form
      .querySelectorAll<HTMLButtonElement>("button")
      .forEach((b) => (b.disabled = true));
    try {
      if (!native)
        throw new Error("Резервные копии доступны в настольном приложении.");
      await action();
    } catch (e) {
      error.textContent = message(e);
    } finally {
      password.value = "";
      passwordAgain.value = "";
      file.value = "";
      status.textContent = "";
      busy = false;
      form
        .querySelectorAll<HTMLButtonElement>("button")
        .forEach((b) => (b.disabled = false));
    }
  };
  root.querySelector<HTMLButtonElement>("[data-backup-export]")!.onclick = () =>
    void operation(async () => {
      if (Array.from(password.value).length < 8)
        throw new Error("Для резервной копии нужен пароль от 8 символов");
      if (password.value !== passwordAgain.value)
        throw new Error("Пароли не совпадают.");
      const encrypted = await invoke<string>("export_backup", {
        password: password.value,
      });
      const url = URL.createObjectURL(
        new Blob([encrypted], { type: "application/json" }),
      );
      const link = document.createElement("a");
      link.href = url;
      link.download = `Moth-backup-${new Date().toISOString().slice(0, 10)}.json`;
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    });
  form.onsubmit = (e) => {
    e.preventDefault();
    void operation(async () => {
      const selected = file.files?.[0];
      if (!selected) throw new Error("Выберите резервную копию.");
      if (selected.size > 8 * 1024 * 1024)
        throw new Error("Резервная копия слишком большая");
      const next = await invoke<Preview>("preview_backup", {
        text: await selected.text(),
        password: password.value,
      });
      if (!dialog.isConnected) {
        discard(next.token);
        return;
      }
      preview = next;
      const s = next.summary;
      const origin = s.format === "android" ? "Android Moth" : "Moth Desktop";
      const encryption = s.encrypted ? t("зашифровано", "encrypted") : t("без шифрования", "not encrypted");
      dialog.querySelector("[data-backup-format]")!.textContent =
        `${origin}${s.appVersion ? ` ${s.appVersion}` : ""} · ${encryption}`;
      root.querySelector("[data-backup-counts]")!.textContent =
        `${t("Серверы", "Servers")}: ${s.servers} · ${t("Собственные серверы", "Local servers")}: ${s.localServers} · ` +
        `${t("Подписки", "Subscriptions")}: ${s.subscriptions} · ${t("Только через VPN", "VPN only")}: ${s.vpnOnlySubscriptions} · ` +
        `${t("Избранное", "Favorites")}: ${s.favorites} · ${t("Правила", "Rules")}: ${s.rules}`;
      const warnings = root.querySelector("[data-backup-warnings]")!;
      warnings.replaceChildren(
        ...s.warnings.map((warning) => {
          const p = document.createElement("p");
          p.textContent = translate(warning);
          return p;
        }),
      );
      replace.checked = false;
      replaceWarning.hidden = true;
      restoreError.textContent = "";
      dialog.showModal();
    });
  };
  replace.onchange = () => (replaceWarning.hidden = !replace.checked);
  cancel.onclick = () => dialog.close();
  dialog.oncancel = (e) => { if (busy) e.preventDefault(); };
  dialog.onclose = () => {
    if (preview) discard(preview.token);
    preview = null;
  };
  confirm.onclick = async () => {
      if (!preview || busy) return;
      busy = true;
      confirm.disabled = cancel.disabled = replace.disabled = true;
      restoreError.textContent = "";
      try {
        const result = await invoke<{ snapshot: Snapshot; undoToken: string }>(
          "confirm_backup",
          {
            token: preview.token,
            replace: replace.checked,
          },
        );
        undoToken = result.undoToken;
        dialog.close();
        update(result.snapshot);
      } catch (e) {
        restoreError.textContent = message(e);
      } finally {
        busy = false;
        confirm.disabled = cancel.disabled = replace.disabled = false;
      }
    };
  root.querySelector<HTMLButtonElement>("[data-backup-undo]")!.onclick = () =>
    void operation(async () => {
      const next = await invoke<Snapshot>("undo_backup", { token: undoToken });
      undoToken = null;
      update(next);
    });
}
