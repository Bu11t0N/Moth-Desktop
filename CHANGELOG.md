# Moth Desktop changelog

**English** · [Русский](CHANGELOG.ru.md)

## [0.4.3](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.4.3)

- Redesigned Home with the Android moth, a dedicated connection area and live session counters.
- Kept desktop navigation on the left and refreshed the server list and settings.
- Preserved light, dark and AMOLED themes and English and Russian.

## [0.4.2](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.4.2)

- Separate server checks from active tunnel checks. Set check timeouts, DNS and HTTPS presets, and review routing rules before importing them.
- Schedule subscriptions per source, require the VPN for selected updates, and see expiry and quota warnings in the app.
- Restore compatible Android settings and profiles with a preview, explicit merge or replace, and undo.
- Customize language, theme, sorting and tray counters. Review daily traffic, optional app attribution and live connections.
- Read bundled changelogs and desktop licenses, or refresh release history from GitHub.

[Android settings coverage](docs/desktop-settings-042.md)

## [0.4.1](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.4.1)

- **Updates:** The Updates page checks for a signed release when opened. Start installation yourself, follow the download progress, or cancel the download.
- **Logs:** Diagnostics includes a live session log with filters and a preview before copying or exporting. It keeps up to 256 events in memory and excludes server URLs and credentials.
- **Compatibility:** Mixed URI lists keep valid servers and flag skipped links. Partial subscription updates preserve previously saved servers, and Android backups keep edits to profiles. Added support for more Xray transport parameters and made connection checks honor the selected HTTPS URL.

These improvements do not guarantee compatibility with every Android provider configuration.

## [0.4.0](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.4.0)

### Profiles and subscriptions

- Import QR images locally and share a supported server as a link or QR code after a warning. Make a personal copy to edit a subscription server. The JSON editor accepts only known fields.
- Keep favorites in their original groups. Filter by name and availability, recheck hidden failures and select from fresh HTTPS measurements. A pending check cannot override a later manual selection.
- Review added, removed and changed servers, quota warnings and provider details. Set a default or per-source User-Agent, preview device headers and control which providers may receive them. The default installation ID is random, not a hardware serial number.

### Connections

- Add single-peer WireGuard support, text rule import/export and optional TUN stack selection. gVisor remains the default; Mixed and System are experimental.
- Group active connections by application, close selected connections when the engine permits it and view recently ended connections within a session.
- Keep live tunnels up when health checks fail and automatic recovery is disabled. Preserve unsaved proxy edits during background status refresh.

### Compatibility

Some Android links, protocol options and provider configurations still do not work on Desktop. Full AmneziaWG is not supported. [0.4.1 priorities](docs/ROADMAP.ru.md) cover interoperability; they are not features of 0.4.0.

[Installation and upgrade](README.md#install-or-upgrade) · [Verification](docs/STATUS.md)

## [0.3.8](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.3.8)

Added preview and confirmation for pasted Moth, v2rayNG, Happ, Hiddify and sing-box import links.

[Earlier releases](https://github.com/Bu11t0N/Moth-Desktop/releases)
