# Desktop engines

Moth Desktop 0.4.0 runs the pinned upstream binaries as separate processes.
Supported standard profiles use Xray or sing-box. Validated [Clash policy
profiles](CLASH.md) use Mihomo and the pinned GeoIP and GeoSite data.
The service, not the webview, constructs and validates engine configurations.

## Profile compatibility

- Xray handles VLESS, Trojan, VMess AEAD, supported Shadowsocks, HTTP(S),
  SOCKS5 and the supported single-peer WireGuard format.
- sing-box handles Hysteria2, TUIC v5 and AnyTLS. Protocol support does
  not imply every transport, extension or provider option is accepted.
- The WireGuard importer accepts a restricted profile, not a general
  wg-quick script. Moth never runs interface hooks. Do not assume full
  AmneziaWG, SSH, ShadowTLS or arbitrary engine JSON support.
- Server extraction does not copy an entire third-party DNS or routing
  policy. Import compatible Clash policies separately and review the preview.
- Some Android profiles remain unsupported. 0.4.1 targets the outstanding
  interoperability cases. Never publish keys, subscription URLs or live
  profiles when reporting a failure.

The optional mixed HTTP/SOCKS listener always authenticates. LAN binds an explicit
private interface address and requires source-IP allowlists; the controller and
private native download channel remain on loopback with separate secrets.
Proxy-only mode creates no TUN and never reports system-wide VPN protection.
Engine counters describe routed application traffic, not billing/wire totals.

The optional persistent guard is separate from engine teardown; without it the
historical fail-open behavior below remains. See STATUS.md for native acceptance.

## Pinned upstream binaries and corresponding sources

- Xray 26.10.21: official XTLS/Xray-core Windows/Linux x64 release.
  Source revision: `1b1647cd9ddf0abc34b981d4611fc03bcac1ca74`.
  Full source: https://github.com/XTLS/Xray-core/tree/1b1647cd9ddf0abc34b981d4611fc03bcac1ca74
  Source archive: https://github.com/XTLS/Xray-core/archive/1b1647cd9ddf0abc34b981d4611fc03bcac1ca74.tar.gz
  Upstream build definitions: `.github/workflows` and `go.mod`/`go.sum` in that revision.
- sing-box 1.12.25: official SagerNet/sing-box Windows/Linux x64 release.
  Source revision: `73bfb99ebce7923c485435e4faf8571b412065a9`.
  Full source: https://github.com/SagerNet/sing-box/tree/73bfb99ebce7923c485435e4faf8571b412065a9
  Source archive: https://github.com/SagerNet/sing-box/archive/73bfb99ebce7923c485435e4faf8571b412065a9.tar.gz
  Upstream build definitions: `.github/workflows`, `release` and `go.mod`/`go.sum` in that revision.

- Mihomo 1.19.33: [upstream source](https://github.com/MetaCubeX/mihomo/tree/v1.19.33).
  [Policy licenses and data origins](../THIRD_PARTY.md#policy-profile-assets)
  are recorded separately. See `policy-assets.lock.json` for policy pins.

The packaged upstream executables are unmodified. Exact archive and executable SHA-256
pins are checked into `engines.lock.json`. The fetch script verifies the archive before
extracting only the named executable, then verifies the executable independently.
Runtime checks the executable against a manifest compiled into the Moth binary;
it does not trust a writable external checksum file. Downloads occur only via the
explicit development fetch command/CI, never on application startup.

## Runtime behavior

The Rust layer accepts typed settings, not caller-selected engine paths or
arbitrary privileged commands. Each launch checks the executable against the
compiled pin. Server checks use HTTPS through a local authenticated proxy.
They verify TLS and reject redirects without changing system routing. A
successful request is not a system VPN connection.

For ordinary VPN profiles, sing-box manages the TUN interface. gVisor is
the default; Mixed and System are experimental. A protected loopback bridge
connects to the upstream process. Numeric endpoint pinning preserves the TLS
server name and transport host. VPN startup requires a routed check, not just
a running process. DNS, IPv6 and per-app routing depend on the selected policy.

The official sing-box executable embeds Wintun via sing-tun v0.7.13. No external writable wintun.dll is loaded or shipped separately. The upstream embedded loader and adapter lifecycle are linked in ARCHITECTURE.md.

Config write, validation, process startup and requests have bounded timeouts. Tokio kill-on-drop plus Windows KILL_ON_JOB_CLOSE jobs own engines. Private adapter routes/DNS and dynamic WFP filters disappear with teardown. The separate optional persistent network block is not removed by engine teardown. See [recovery](SERVICE.md).

## Verification and remaining limits

The native configuration matrix covers VLESS/Trojan TCP, WS, gRPC, XHTTP, Reality/Vision, private-only unencrypted VLESS. Loopback tests carry HTTP 204 and reject wrong credentials, including an interface-bound authenticated bridge. Disposable Windows VM tests exercise actual TUN routing and service lifecycle; exact passing evidence is recorded in STATUS.md after completion. No all-provider/transport interoperability or comprehensive DNS/IPv6 leak guarantee is implied.

## Android patch review

Android VpnService.protect is not transplanted to desktop. Separate upstream core processes avoid the Android combined-libbox qpack conflicts. Desktop shutdown is verified separately rather than assuming Android patches apply. Only isolated test server freedom outbounds permit private destinations. No engine source patches are used.

Development directories are not trusted installation locations. Production
engines use the protected installation. Real provider behavior, sleep/resume
and recovery after power loss require separate tests. See [status](STATUS.md).
