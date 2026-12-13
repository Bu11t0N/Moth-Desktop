import { currentLanguage } from "./preferences";

const t = (ru: string, en: string) => (currentLanguage() === "en" ? en : ru);
const limit = 2 * 1024 * 1024;

// Check dimensions before allocating pixels. Only PNG and JPEG are accepted.
// In particular an SVG must not be interpreted as a document.
function dimensions(data: DataView): [number, number] {
  if (
    data.getUint32(0) === 0x89504e47 &&
    data.getUint32(4) === 0x0d0a1a0a &&
    data.getUint32(12) === 0x49484452
  ) {
    return [data.getUint32(16), data.getUint32(20)];
  }
  if (data.getUint16(0) === 0xffd8) {
    for (let offset = 2; offset + 8 < data.byteLength;) {
      if (data.getUint8(offset++) !== 0xff) break;
      while (data.getUint8(offset) === 0xff) offset++;
      const marker = data.getUint8(offset++);
      const length = data.getUint16(offset);
      if (length < 2 || marker === 0xda) break;
      if ([0xc0, 0xc1, 0xc2].includes(marker)) {
        return [data.getUint16(offset + 5), data.getUint16(offset + 3)];
      }
      offset += length;
    }
  }
  throw new Error();
}

async function decodeQr(file: File): Promise<string> {
  if (file.size > 8 * 1024 * 1024) throw new Error();
  const [width, height] = dimensions(new DataView(await file.arrayBuffer()));
  if (
    !width ||
    !height ||
    width * height > 16_777_216 ||
    Math.max(width, height) > 8192
  ) {
    throw new Error();
  }
  const bitmap = await createImageBitmap(file);
  const canvas = document.createElement("canvas");
  try {
    const scale = Math.min(1, 1600 / Math.max(bitmap.width, bitmap.height));
    canvas.width = Math.round(bitmap.width * scale);
    canvas.height = Math.round(bitmap.height * scale);
    const context = canvas.getContext("2d")!;
    context.fillStyle = "#fff";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const pixels = context.getImageData(0, 0, canvas.width, canvas.height);
    const { default: jsQR } = await import("jsqr");
    try {
      const code = jsQR(pixels.data, pixels.width, pixels.height);
      if (!code?.data.trim()) throw new Error();
      return code.data;
    } finally {
      pixels.data.fill(0);
    }
  } finally {
    bitmap.close();
    canvas.width = 0;
  }
}

export function bindServerImport(dialog: HTMLDialogElement) {
  const field = dialog.querySelector<HTMLTextAreaElement>("#server-links")!;
  const error = dialog.querySelector<HTMLElement>("#import-error")!;
  const actions = document.createElement("div");
  actions.className = "server-import-actions";
  field.after(actions);
  let revision = 0;
  field.addEventListener("input", () => {
    revision++;
  });
  dialog.addEventListener("close", () => {
    revision++;
  });
  const read = async (load: () => Promise<string>, failure: string) => {
    const current = ++revision;
    error.textContent = "";
    try {
      const value = await load();
      if (
        !value.trim() ||
        value.includes("\0") ||
        new TextEncoder().encode(value).length > limit
      ) {
        throw new Error();
      }
      if (current !== revision || !dialog.open || !dialog.isConnected) return;
      field.value = value;
      field.focus();
    } catch {
      if (current === revision && dialog.open) error.textContent = failure;
    }
  };
  const button = (text: string, action: () => void) => {
    const item = document.createElement("button");
    item.type = "button";
    item.className = "button subtle";
    item.textContent = text;
    item.onclick = action;
    actions.append(item);
  };
  button(
    t("Из буфера", "Paste"),
    () =>
      void read(
        () => navigator.clipboard.readText(),
        t(
          "Не удалось прочитать текст. Вставьте ссылки с помощью Ctrl+V.",
          "Could not read the text. Paste links with Ctrl+V.",
        ),
      ),
  );
  for (const qr of [false, true]) {
    const input = document.createElement("input");
    input.hidden = true;
    input.type = "file";
    input.accept = qr ? "image/png,image/jpeg" : ".txt,.json,.yaml,.yml,.conf";
    actions.append(input);
    button(qr ? t("QR из файла", "QR image") : t("Из файла", "Open file"), () =>
      input.click(),
    );
    input.onchange = () => {
      const file = input.files?.[0];
      input.value = "";
      if (!file) return;
      void read(
        async () => {
          if (qr) return decodeQr(file);
          if (file.size > limit) throw new Error();
          return new TextDecoder("utf-8", { fatal: true }).decode(
            await file.arrayBuffer(),
          );
        },
        qr
          ? t(
              "QR не распознан. Выберите PNG или JPEG до 8 МБ и 16 Мп.",
              "QR not recognized. Choose a PNG or JPEG up to 8 MB and 16 MP.",
            )
          : t(
              "Выберите непустой текстовый файл UTF-8 до 2 МБ.",
              "Choose a non-empty UTF-8 text file up to 2 MB.",
            ),
      );
    };
  }
}
