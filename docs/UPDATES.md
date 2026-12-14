# Signed desktop updates

Signed in-app updates are available from the full Windows installer and the
Ubuntu package, starting with 0.3.3. Earlier clients need a manual upgrade.
For 0.4.0 use the [release files](https://github.com/Bu11t0N/Moth-Desktop/releases/tag/v0.4.0)
and the [installation instructions](../README.md#install-or-upgrade).
The Windows ZIP is for manual service setup.

In 0.4.1, open **Updates** to check the fixed Moth Desktop GitHub release feed.
The page shows the current and available versions. Select **Download and install**
to start explicitly; you can cancel an active download. If you leave the page
while it is downloading, return and choose **Install** to continue.
Settings also retains the manual update controls. The shared Rust verifier accepts only bounded metadata signed by the compiled public key,
this application identifier, IPC 2 and a strictly newer three-part version. Both
platform artifacts have exact versioned repository URLs, sizes, SHA-256 and
independent package signatures. HTTPS and SHA-256 alone are insufficient. There
is no runtime key/endpoint override. The signing format is the official Tauri
signer's minisign format; streaming verification checks complete package bytes.

Download progress reports actual bytes. Installation disconnects the caller's
VPN through the existing confirmed-stop barrier and requests Windows UAC or
Linux polkit authorization. Another account's connection is not disconnected:
the privileged verifier must acquire an exclusive protected kernel lease before
preparing any installation. Each tunnel holds a shared lease throughout startup
and its lifetime. The helper independently verifies the installed version,
metadata signature, copied package signature/hash and embedded package version.
Only the protected copy can execute; requests never select privileged commands
or output paths. The privileged helper does not read profile storage.

The ordinary-user GUI exits itself once the helper confirms verified preparation.
A temporary copy of the same GUI displays public installation/rollback status
without loading profiles or initializing the VPN adapter. It restarts the fixed
installed GUI as the original ordinary user after success; failures offer opening
the retained previous version. An unconfirmed recovery does not automatically
restart it. Remaining GUI processes cause installation refusal, not forced kills.

Windows applies the complete NSIS GUI/service/core transaction with its existing
health check and full-tree rollback. The running helper is stored separately in
the administrator-owned ProgramData Moth Desktop maintenance/version directory,
so replacing the Program Files application tree cannot lock its executable.
Same-version helper retries compare bytes and do not overwrite a running helper.
Installer child processes are suspended until assigned to a kill-on-close Job
Object. Linux uses apt/dpkg for every executable replacement and dpkg-repack for
a protected backup of the installed package. The old package is reinstalled on
failure, and its daemon health or prior stopped state is independently checked.
No direct replacement of dpkg-owned files is performed. Linux child process
groups are reaped before considering rollback. Only the Moth package is selected
for update; apt may satisfy its declared dependencies from configured OS sources.

Protected jobs retain public package copies, previous-package backups and bounded
credential-free status under the platform state directory. Profiles remain in
the same Windows account-bound DPAPI storage or Linux Secret Service collection.
Removal preserves profiles and maintenance backups rather than recursively
deleting user or unknown files. The updater key signs updates; it is not Windows
Authenticode. Private signing keys/passwords are never repository or release assets.

The two-build native acceptance driver is debug-only and guarded for disposable
hosted CI. Its isolated source tree compiles a separate ephemeral trust anchor
and fixed HTTPS fixture endpoint; it does not add a runtime endpoint/key override.
The guest OS trusts only that job's temporary test CA, removed during cleanup.
The CI harness performs administrator authorization while the ordinary-user GUI
and the unchanged privileged verifier perform the real update. Production builds
always request UAC/polkit authorization. The monitor has a distinct application
identity and an atomic restart guard. Test installers, private keys and compiled
test trust anchors are never release artifacts or shared-cache uploads.

## Manual production workflow

`Signed desktop release` is dispatched manually from `main`, with the numeric
successful `Desktop checks` run for that exact source revision. All five jobs,
including both native signed-update jobs, must pass. It downloads only that run's
production ZIP/NSIS/deb artifacts. The protected `release` environment supplies
the encrypted Tauri key and password through environment variables; signer output
is suppressed, and no key/password enters process arguments or release assets.
The compiled public key verifies metadata and every package signature on Windows
and Linux. SHA256SUMS covers packages, signatures, metadata and notes.

The default `publish=false` produces a verified artifact for review. Only an
explicit manual dispatch with `publish=true` creates the versioned GitHub Release
and tag after verification. Existing tags/releases are refused; assets are never
overwritten by a rerun. Publication uses a draft until all assets have uploaded.
[The 0.3.3 production workflow](https://github.com/Bu11t0N/Moth-Desktop/actions/runs/43748619093)
signed and verified all packages on Windows/Linux before publication. Its accepted
runtime source and native evidence are recorded in STATUS.md. Metadata uses a
separate concise UTF-8 update summary; full instructions remain in RELEASE.txt.
