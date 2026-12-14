import { invoke } from "@tauri-apps/api/core";
import { call, type Snapshot, type Profile } from "./api";
import { currentLanguage } from "./preferences";
import { experiencePreferences } from "./experience";
import "./serverActions.css";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
type Changed = (state: Snapshot, clearProbe?: string) => void;

function describe(code: unknown) {
  switch (code) {
    case "clipboardUnavailable":
      return t("Буфер обмена недоступен.", "Clipboard unavailable.");
    case "serverMissing":
    case "serverChanged":
      return t(
        "Сервер изменился. Откройте его заново.",
        "Server changed. Open it again.",
      );
    case "serverLimit":
      return t(
        "В библиотеке уже 1000 серверов.",
        "The library already contains 1,000 servers.",
      );
    case "copyRequired":
      return t(
        "Сначала создайте личную копию.",
        "Create a personal copy first.",
      );
    case "invalidServerEdit":
      return t(
        "Проверьте JSON, название, адрес, порт и параметры защиты. Тип транспорта и защиты менять нельзя.",
        "Check JSON, name, address, port and security options. Transport and security types must stay unchanged.",
      );
    case "qrTooLarge":
      return t(
        "Ссылка слишком длинная для QR. Скопируйте её.",
        "This link is too long for a QR code. Copy the link instead.",
      );
    default:
      return t(
        "Не удалось выполнить действие. Проверьте профиль и хранилище.",
        "Action failed. Check this profile and protected storage.",
      );
  }
}

function button(label: string, run: () => void, primary = false) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = primary ? "button" : "button subtle";
  b.textContent = label;
  b.onclick = run;
  return b;
}

type Matrix = { width: number; cells: number[] };

function draw(matrix: Matrix) {
  const canvas = document.createElement("canvas");
  const size = matrix.width + 8;
  const scale = Math.floor(768 / size);
  canvas.width = canvas.height = size * scale;
  canvas.setAttribute("role", "img");
  canvas.setAttribute("aria-label", t("QR-код сервера", "Server QR code"));
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "white";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "black";
  matrix.cells.forEach((value, i) => {
    if (value)
      ctx.fillRect(
        ((i % matrix.width) + 4) * scale,
        (Math.floor(i / matrix.width) + 4) * scale,
        scale,
        scale,
      );
  });
  matrix.cells.fill(0);
  return canvas;
}

function openMenu(
  root: HTMLElement,
  p: Profile,
  managed: boolean,
  connected: boolean,
  changed: Changed,
) {
  const dialog = document.createElement("dialog");
  dialog.className = "server-actions";
  dialog.setAttribute("aria-labelledby", "server-action-title");
  const title = document.createElement("h2");
  title.id = "server-action-title";
  title.textContent = p.name;
  title.translate = false;
  const details = document.createElement("p");
  details.className = "dialog-help";
  details.translate = false;
  details.textContent = [p.protocol, p.host, p.port].join(" · ");
  const body = document.createElement("div");
  body.className = "server-action-body";
  const error = document.createElement("p");
  error.className = "dialog-error";
  error.setAttribute("role", "alert");
  const close = button(t("Закрыть", "Close"), () => dialog.close());
  dialog.append(title, details, body, error, close);
  root.append(dialog);
  let pending = false;
  let timeout: ReturnType<typeof setTimeout>;
  const clearQr = () => {
    const canvas = body.querySelector("canvas");
    if (canvas) {
      canvas.width = 0;
      canvas.remove();
    }
    clearTimeout(timeout);
    document.removeEventListener("visibilitychange", hideQr);
    window.removeEventListener("blur", hideQr);
  };
  function hideQr() {
    clearQr();
    if (dialog.open) dialog.close();
  }
  dialog.onclose = () => {
    clearQr();
    body.replaceChildren();
    dialog.remove();
  };
  const task = async (action: () => Promise<void>) => {
    if (pending) return;
    pending = true;
    error.textContent = "";
    const enabled = body.querySelectorAll<HTMLButtonElement>("button:enabled");
    enabled.forEach((b) => (b.disabled = true));
    try {
      await action();
    } catch (e) {
      error.textContent = describe(e);
    } finally {
      enabled.forEach((b) => (b.disabled = false));
      pending = false;
    }
  };
  const help = (text: string) => {
    const info = document.createElement("p");
    info.className = "dialog-help";
    info.textContent = text;
    return info;
  };
  function share() {
    const warning = help(
      t(
        "Ссылка и QR-код содержат данные авторизации. Передавайте их только доверенным людям. Другие программы могут прочитать буфер обмена.",
        "The link and QR code contain credentials. Share only with people you trust. Other apps may read the clipboard.",
      ),
    );
    const result = document.createElement("div");
    result.setAttribute("role", "status");
    const start = (qr: boolean) =>
      void task(async () => {
        clearQr();
        result.replaceChildren();
        const matrix = await invoke<Matrix | null>("export_server", {
          id: p.id,
          qr,
          confirmed: true,
        });
        if (!dialog.open || !dialog.isConnected) {
          matrix?.cells.fill(0);
          return;
        }
        if (!qr) {
          result.textContent = t("Ссылка скопирована.", "Link copied.");
          return;
        }
        if (!matrix) return;
        if (document.hidden || !document.hasFocus()) {
          matrix.cells.fill(0);
          hideQr();
          return;
        }
        result.append(
          draw(matrix),
          help(
            t(
              "QR-код скроется через минуту или при смене окна.",
              "The QR code closes after one minute or when you switch windows.",
            ),
          ),
        );
        timeout = setTimeout(hideQr, 60000);
        document.addEventListener("visibilitychange", hideQr);
        window.addEventListener("blur", hideQr);
      });
    const copy = button(t("Копировать ссылку", "Copy link"), () =>
      start(false),
    );
    body.replaceChildren(
      warning,
      button(t("Показать QR-код", "Show QR code"), () => start(true)),
      copy,
      result,
    );
    close.focus();
  }
  function save(command: string, args: Record<string, unknown>, clear = false) {
    void task(async () => {
      const next = await call(command, { id: p.id, ...args });
      dialog.close();
      changed(next, clear ? p.id : undefined);
    });
  }
  function rename() {
    const input = document.createElement("input");
    input.value = p.name;
    input.autocomplete = "off";
    input.maxLength = 160;
    input.setAttribute("aria-label", t("Название сервера", "Server name"));
    const apply = button(
      t("Сохранить", "Save"),
      () => save("rename_server", { name: input.value }),
      true,
    );
    body.replaceChildren(input, apply);
    input.onkeydown = (event) => {
      if (event.key === "Enter") apply.click();
    };
    input.select();
  }
  function edit(duplicate: boolean) {
    void task(async () => {
      const original = await invoke<string>("server_edit_template", {
        id: p.id,
      });
      if (!dialog.open || !dialog.isConnected) return;
      const field = document.createElement("textarea");
      field.setAttribute(
        "aria-label",
        t("Параметры сервера JSON", "Server settings JSON"),
      );
      field.autocomplete = "off";
      field.spellcheck = false;
      field.rows = 13;
      field.maxLength = 16384;
      const draft = JSON.parse(original);
      if (duplicate)
        draft.name =
          Array.from(p.name).slice(0, 150).join("") + t(" · копия", " · copy");
      field.value = JSON.stringify(draft, null, 2);
      const note = help(
        t(
          "Ключи и пароли сохраняются. Меняйте адрес и SNI только по инструкции провайдера. Значение null оставляет прежний путь или имя сервиса.",
          "Keys and passwords are kept. Only change the address and SNI as directed by your provider. Keep null to preserve the existing path or service name.",
        ),
      );
      const apply = button(
        duplicate ? t("Создать копию", "Create copy") : t("Сохранить", "Save"),
        () =>
          save(
            "save_server_edit",
            { original, input: field.value, duplicate },
            !duplicate,
          ),
        true,
      );
      body.replaceChildren(note, field, apply);
      field.focus();
    });
  }
  const remove = button(t("Удалить", "Delete"), () => {
    body.replaceChildren(
      help(
        t(
          "Удалить сервер из локального списка?",
          "Remove this server from the local list?",
        ),
      ),
      button(
        t("Удалить", "Delete"),
        () => save("remove_server", {}, true),
        true,
      ),
    );
    close.focus();
  });
  remove.disabled = connected;
  body.append(
    button(t("Ссылка и QR-код", "Link and QR code"), share),
    button(t("Создать копию в «Моих серверах»", "Copy to My servers"), () =>
      edit(true),
    ),
  );
  if (managed) {
    body.append(
      help(
        t(
          "Для изменения профиля подписки создайте личную копию.",
          "Create a personal copy to edit a subscription profile.",
        ),
      ),
    );
  } else {
    body.append(button(t("Переименовать", "Rename"), rename));
    if (!connected && experiencePreferences().editServers)
      body.append(
        button(t("Редактировать JSON", "Edit JSON"), () => edit(false)),
      );
  }
  if (connected)
    body.append(
      help(
        t(
          "Для изменения подключения или удаления отключите VPN.",
          "Disconnect before editing connection settings or deleting this server.",
        ),
      ),
    );
  body.append(remove);
  dialog.showModal();
}

export function bindServerActions(
  root: HTMLElement,
  state: Snapshot,
  busy: boolean,
  active: boolean,
  changed: Changed,
) {
  const profiles = new Map(state.profiles.map((p) => [p.id, p]));
  const managed = new Set([
    ...(state.archived ?? []),
    ...(state.subscriptions ?? []).flatMap((s) => s.profiles),
  ]);
  const locked = busy || !!root.querySelector("[data-probe-progress]");
  root.querySelectorAll<HTMLElement>("[data-server-id]").forEach((row) => {
    const id = row.dataset.serverId!;
    const p = profiles.get(id);
    const action = row.querySelector<HTMLButtonElement>(
      "[data-server-actions]",
    );
    if (!action || !p) return;
    action.disabled = locked;
    action.onclick = () =>
      openMenu(
        root,
        p,
        managed.has(id),
        active && state.selected === id,
        changed,
      );
    row.oncontextmenu = (event) => {
      event.preventDefault();
      action.focus();
      action.click();
    };
    row.onkeydown = (event) => {
      if (
        event.key === "ContextMenu" ||
        (event.shiftKey && event.key === "F10")
      ) {
        event.preventDefault();
        action.focus();
        action.click();
      }
    };
  });
}
