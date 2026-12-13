# Moth Desktop

**English** · [Русский](README.ru.md)

Moth Desktop is the Windows and Ubuntu client for [Moth](https://github.com/Bu11t0N/Moth).
Connect through a system VPN or run an authenticated HTTP/SOCKS proxy for selected
applications. You need your own server or subscription.

[Windows x64 installer](https://github.com/Bu11t0N/Moth-Desktop/releases/download/v0.4.0/Moth-0.4.0-windows-x64-setup.exe) · [Ubuntu 24.04 x64 package](https://github.com/Bu11t0N/Moth-Desktop/releases/download/v0.4.0/Moth-0.4.0-linux-x64.deb) · [Release files and checksums](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.4.0)

## What's new in 0.4.0

- Transfer a supported server using a QR image or link. Rename it, or make a personal copy and edit the supported JSON fields without replacing a subscription entry.
- Review subscription changes, expiry and remaining traffic. Choose a default User-Agent or override it per subscription. Device data requires permission for the specific source.
- Filter a group, test the servers and select the fastest fresh response. A manual selection takes precedence over a pending automatic check.
- Import and export text routing rules. View connections grouped by application and close selected connections when the engine supports it.
- Failed health checks no longer tear down a working tunnel when automatic recovery is off.

**Android compatibility is partial.** Some servers accepted on Android still cannot
be imported or connected on Desktop. Extending support for those profiles is the
focus of 0.4.1. See the [changelog](CHANGELOG.md) and [engine limits](docs/ENGINES.md).

## Install or upgrade

Back up your library with a password before upgrading. Disconnect and quit Moth
from the tray. Do not remove your existing profile.

- **Windows x64:** install Microsoft Edge WebView2 Runtime if needed. Run the
  setup executable, approve installation of the service and open Moth Desktop
  from Start. The installer includes the app, service, maintenance helper, Xray,
  sing-box, Mihomo and policy data. Do not replace only the GUI executable.
  The ZIP has a separate [manual service setup](docs/SERVICE.md); use the full
  installer for in-app updates.
- **Ubuntu 24.04 x64:** in the download directory, run
  `sudo apt install ./Moth-0.4.0-linux-x64.deb`. Open Moth Desktop from the app
  menu. Requires systemd, systemd-resolved and an unlocked, password-protected
  Secret Service keyring. See [Linux setup](docs/LINUX.md).

The built-in updater verifies signed metadata and package signatures. These
are **not Windows Authenticode**. For a manual download, compare the SHA-256
with the release's `SHA256SUMS`. See [updates](docs/UPDATES.md).

## First connection

1. Open **Servers**. Add a supported URI, file or QR image, or choose **Add subscription**.
   For a client import link, review the server or HTTPS source before confirming.
   Pasting a link does not change OS link handlers.
2. Select the server. An optional HTTPS check measures the request through the
   server, not ICMP ping. A successful check alone does not turn on the VPN.
3. Connect in VPN mode for system routing or in proxy mode for apps configured
   to use that proxy. Verify the mode shown in the status panel.

QR codes and server links can contain credentials. Share them only with trusted
recipients. The Windows library uses account-bound DPAPI; copying its files to
another account is not a portable backup. Use the encrypted export instead.

## Supported profiles and limits

Moth accepts supported URI and Base64 lists, selected sing-box and Xray JSON,
and a [validated subset of Clash policies](docs/CLASH.md). Protocol support
includes VLESS, Trojan, VMess AEAD, Shadowsocks AEAD/2022, HTTP(S), SOCKS5,
Hysteria2, TUIC v5, AnyTLS and single-peer WireGuard. Not every transport or
option within these families is supported. A full AmneziaWG implementation
and arbitrary engine configurations are not included.

If an import fails, check the protocol and transport first. For a report,
include the app version and the error text with private details removed.
Never post subscription URLs, keys, QR images or unredacted profiles.

The optional persistent network block remains active after Disconnect or Exit.
Use **Settings → Release Moth network block** to restore normal access.
See [service and recovery](docs/SERVICE.md) before uninstalling. A proxy covers
only configured apps. No guarantee is made for concurrent VPNs or every network
change, sleep or power-loss scenario.

## Development

Use Node.js 22.12+, stable Rust and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).
On Windows use the MSVC Rust target, Microsoft C++ Build Tools and WebView2.

```sh
npm ci
npm run engines:fetch
npm run desktop:dev
```

`npm run dev` is a browser-only preview. It cannot store a library or connect.
The Rust domain and platform crates are independent of Tauri. The native adapter
lives in `src-tauri/`, the interface in `src/`, and the service, engine, IPC and
update components in `crates/`. See [architecture](docs/ARCHITECTURE.md).

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm run engines:test
npm run build
npx playwright install chromium
npm test
python scripts/license-notices.py
```

Local tests do not establish native installation or system VPN acceptance. Run
privileged service, routing, firewall and DNS tests only in a [disposable VM](docs/TUN-ACCEPTANCE.md).
See [verification history](docs/STATUS.md) and [Windows packaging](docs/SERVICE.md).

## License

[GPL-3.0-or-later](LICENSE) · [Third-party notices](THIRD_PARTY.md)
