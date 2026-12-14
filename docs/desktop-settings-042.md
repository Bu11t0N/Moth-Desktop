# Moth Desktop 0.4.2: Android settings coverage

Reference: Moth Android 1.0.4, commit `554ff62`. Desktop uses one set of connection settings; it does not copy Android's Wi-Fi/mobile profiles or hotspot sharing.

| Android section | Desktop behavior | Differences |
| --- | --- | --- |
| Connection | Separate start-at-login and connect-on-launch controls, reconnect and failover, optional choice from fresh HTTPS results, existing persistent kill switch. | Cold auto-connect uses the last server; no global TLS fragmentation, UDP noise or multiplexing switch. |
| Checks | Separate live-tunnel and server check URLs and timeouts, HTTPS presets, up to four concurrent server checks, configurable result age. | TCP checks the port only. It cannot verify the VPN or automatically select a server, and is unavailable while the kill switch is active. |
| Routing and DNS | Ordered rules with review before file/text import, movement, export and duplicate checks; DNS presets; DoH/DoT/IP; MTU and IPv6. | No generic regional rule. The OS may resolve the VPN server name before the tunnel starts. No mobile DNS-leak toggle. |
| Split tunneling | Bypass/only-selected, with validated executable paths for this OS. An empty list sends all apps through the VPN. | No Android package IDs or automatic inventory of installed apps. |
| Subscriptions | Per-source schedule, protected-only updates without direct fallback, quota/expiry warnings, provider and User-Agent controls. | Warnings appear in the app. No mobile background scheduler or inherited device-sharing consent. |
| Interface | System/Russian/English, light/dark/system, AMOLED, bounded heading size, persistent server sorting and detailed check status, optional tray counters. | The desktop tray only shows supported live counters. |
| Statistics and app traffic | Day/week/month totals from observed counters with optional app attribution by executable name. | The daily history uses UTC. Unobserved and bypass traffic is not attributed to apps. |
| Resources and connections | Actual CPU use for the app process, grouping/order for live and recent connections and explicit confirmation before closing. | No mobile battery estimate. Details and close operations depend on the engine. |
| Backups | Encrypted Desktop export, preview/import of supported Android and Desktop backups, explicit merge/replace and undo. Reconnect after reviewing settings. | Compatible health and probe fields follow Desktop limits. No Android-format export; Android package IDs, private grants and mobile profiles are not applied. |
| Updates | Existing signed update flow. | Stable Desktop channel; no Android beta feed. |
| Developer settings | Log capture levels, timestamp-only crash markers, optional server JSON editing and subscription history, allowlisted subscription field names. | Field names only for ordinary subscriptions, not Clash; values and credentials stay out of these diagnostics. |
| Release history, licenses and source | Bundled release notes, explicit GitHub refresh and license/source links. | Desktop components are listed, not Android dependencies. |

See [isolated tunnel testing](TUN-ACCEPTANCE.md). These settings do not imply that every mobile provider configuration works in the desktop engines.
