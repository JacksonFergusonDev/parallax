# Releasing Parallax

A release is one pushed tag. [`.github/workflows/release.yml`](../.github/workflows/release.yml) reruns CI on the tagged commit while building the macOS, Linux, and Windows apps and all six CLI targets. Once CI and every build pass, it publishes a GitHub release, redeploys [the site](../site/) and updates the Homebrew formula. Nothing about a version is edited by hand outside `CHANGELOG.md`.

## Cutting a release

1. Add what changed for users under **Unreleased** in [`CHANGELOG.md`](../CHANGELOG.md), in the same commit as each change. Before releasing, compare the notes with `git log --oneline $(git describe --tags --abbrev=0)..` and add any user-visible `feat` or `fix` commits that are missing. These notes become the GitHub release notes, the update banner's **What's New** and the site's version list, so write them for users, following house-style's writing rules.
2. On `main`, run `just release 1.2.3` with the Git hooks installed (`prek install`). Preflight checks that the checkout is clean and matches `origin/main`, the changelog has unreleased notes, and the requested version is valid and unused in the changelog and in local and remote tags.
3. The command updates the manifests and Cargo lockfile, dates the changelog section, commits `chore(release): v1.2.3`, tags `v1.2.3`, and pushes `main` and the tag together. The commit and push run the usual Git hooks. GitHub Actions runs CI again against the tagged commit before publishing. If a step fails or you interrupt it, the command removes the new tag and restores the starting commit.

Add `--dry-run` to stop after preflight. Add `--no-push` to stop after committing and tagging. The pre-push checks run when you push the commit and tag.

The release always updates `CHANGELOG.md`, even when the manifests already have the requested version. The changelog change triggers the Markdown and Ruff checks at commit time and the full Rust, app, site, and Python build, lint, type and test checks configured for pre-push. The pnpm lockfile hooks run when their respective package manifest or lockfile changes.

To check a release builds without publishing anything, run the Release workflow by hand from the Actions tab, or `gh workflow run release.yml --ref BRANCH`. That dry run checks the manifests agree, reruns CI, builds and signs the desktop apps and all six CLI archives, and keeps `latest.json` and the Homebrew formula as workflow artifacts. It creates no release, deploys no site and pushes nothing to the tap. Pull requests don't start one automatically, because a dry run holds most of the account's macOS and Windows runners for a long time and a real release publishes nothing until every build has passed. Run one by hand before merging a change to how releases are built. GitHub only offers the manual run for workflows on `main`.

A version with a hyphen, such as `1.3.0-beta.1`, is published as a prerelease. It appears on the site's version list, but the download button, the in-app updater and Homebrew keep offering the newest stable version.

The workflow stops before publishing if the tag and manifests disagree, the changelog has no section for the version, or any CI job fails. The release stays a draft until every file is uploaded.

## What a release contains

| File | Used by |
| --- | --- |
| `Parallax_<version>_universal.dmg` | macOS download. One universal app for Apple silicon and Intel, since a browser can't reliably tell them apart. |
| `Parallax_<version>_universal.app.tar.gz` and `.sig` | macOS in-app updater, which checks the signature against the public key in `tauri.conf.json`. |
| `Parallax_<version>_amd64.AppImage`, `Parallax_<version>_aarch64.AppImage`, and `.sig` | Linux x64 and arm64 AppImage downloads and in-app updater targets. |
| `Parallax_<version>_amd64.deb`, `Parallax_<version>_arm64.deb`, and `.sig` | Linux x64 and arm64 Debian packages (bundling `/lib/udev/rules.d/69-parallax-kindle.rules`) and in-app updater targets. |
| `Parallax_<version>_x64-setup.exe`, `Parallax_<version>_arm64-setup.exe`, and `.sig` | Windows x64 and arm64 NSIS installers (per-user install, bundled VC runtime) and in-app updater targets. |
| `latest.json` | The updater's manifest, read from `releases/latest/download/latest.json`, so prereleases never reach it. Lists 12 platform entries: `darwin-aarch64`, `darwin-x86_64`, `linux-x86_64`, `linux-x86_64-appimage`, `linux-x86_64-deb`, `linux-aarch64`, `linux-aarch64-appimage`, `linux-aarch64-deb`, `windows-x86_64`, `windows-x86_64-nsis`, `windows-aarch64`, and `windows-aarch64-nsis`. |
| `parallax-cli-<version>-<target>.tar.gz` / `.zip` and `.sha256` | Prebuilt CLI archives for all 6 targets (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`), used by Homebrew, `cargo binstall`, and direct downloads. macOS and Linux use `.tar.gz`; Windows uses `.zip`. Each holds `parallax-cli`, the matching `kepubify`, and `LICENSE`. |

## Secrets

Set these under the repository's **Settings › Secrets and variables › Actions**.

| Secret | Needed for | Without it |
| --- | --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Signing updates across macOS, Linux, and Windows | The app builds fail (dry runs fall back to a throwaway key). |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | The key's password | Leave unset; the current key has none. |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | macOS Developer ID signing | The Mac app is signed ad hoc. macOS blocks it on first open until the user chooses **Open Anyway** in **System Settings › Privacy & Security**. |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | macOS notarization (`APPLE_PASSWORD` is an app-specific password) | The Mac app isn't notarized. |
| `TAP_GITHUB_TOKEN` | Pushing `Formula/parallax-cli.rb` to `JacksonFergusonDev/homebrew-tap` | The formula update is skipped with a warning. A fine-grained token with **Contents: read and write** on the tap only. |

Windows Authenticode signing is optional and not currently configured in the release workflow. Until a Windows code-signing certificate is wired in, the NSIS installers are unsigned and Windows Defender SmartScreen prompts users to choose **More info › Run anyway** on first run (documented on the site's download page). In-app updates on Windows are still verified with `TAURI_SIGNING_PRIVATE_KEY`.

### The update signing key

The key pair was generated with `pnpm --dir app tauri signer generate -w ~/.tauri/parallax-updater.key`. Its public key is in `app/src-tauri/tauri.conf.json` under `plugins.updater.pubkey`; the private key is stored as a secret with `gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/parallax-updater.key`.

Keep a copy of the private key in a password manager. Every installed copy of Parallax trusts only this key, so losing it means existing users can't receive updates and must download the next version by hand. Never commit it.

### Developer ID signing

Signing needs an Apple Developer Program membership. Create a **Developer ID Application** certificate, export it with its private key from Keychain Access as a `.p12`, then store `base64 -i cert.p12 | gh secret set APPLE_CERTIFICATE`, its export password as `APPLE_CERTIFICATE_PASSWORD`, and the identity name (`Developer ID Application: Name (TEAMID)`) as `APPLE_SIGNING_IDENTITY`. Tauri imports it into a temporary keychain, signs the app, the kepubify sidecar and the disk image, and notarizes when the `APPLE_ID` secrets are set. Until then, releases are signed ad hoc and the site's download page shows how to open an app Apple hasn't notarized. Once releases are notarized, set `notarized` to `true` in `site/src/lib/site.ts` to remove those steps.

## The site

[`.github/workflows/site.yml`](../.github/workflows/site.yml) deploys `site/` to GitHub Pages when the site changes on `main`, when run by hand, and after each release. One-time setup:

1. **Settings › Pages › Source:** GitHub Actions.
2. A DNS `CNAME` record from `parallax.jacksonferguson.me` to `jacksonfergusondev.github.io`.
3. **Settings › Pages › Custom domain:** `parallax.jacksonferguson.me`. Deploys from Actions ignore `site/public/CNAME`, so the domain must be set here.
4. **Settings › Environments › github-pages › Deployment branches and tags:** add the tag rule `v*` beside `main`. GitHub only lets the default branch deploy to Pages, and the release workflow redeploys the site from its tag.
5. Once the certificate is issued, tick **Enforce HTTPS**.

## Linux release compatibility

The Linux release jobs build on Ubuntu 24.04. Use that as the minimum Ubuntu release for the AppImage, Debian package, and CLI archive. Before advertising an older distribution, build on a compatible baseline and verify the released artifacts there. The CLI archive links against the system libarchive, so install the distribution's libarchive runtime package if it is missing.

## Installing the CLI

- Homebrew (macOS): `brew install jacksonfergusondev/tap/parallax-cli`. The formula installs the prebuilt macOS archive and points `PARALLAX_KEPUBIFY` at the kepubify beside it. `brew install --HEAD` builds `main` from source against Homebrew's kepubify instead. Each stable release delegates updating the formula's version, archive URLs and SHA256 checksums for `aarch64-apple-darwin` and `x86_64-apple-darwin` to `ci-cd-release-infrastructure`'s `update-homebrew-binary.yml` workflow.
- Prebuilt archives and `cargo binstall` (macOS, Linux, Windows): download the matching `.tar.gz` or `.zip` from GitHub Releases (each bundles `kepubify` beside `parallax-cli`), or run `cargo binstall --git https://github.com/JacksonFergusonDev/parallax parallax-cli` to install the CLI binary. With `cargo binstall`, install `kepubify` separately to send books to a Kobo.
- Cargo (from source): `cargo install --locked --git https://github.com/JacksonFergusonDev/parallax parallax-cli` builds from source. It needs `kepubify` on `PATH` (for example `brew install kepubify` on macOS) or `PARALLAX_KEPUBIFY` set to send books.

The CLI isn't on crates.io. Publishing it would mean publishing all ten workspace crates, and crates.io ignores the `[patch]` that substitutes the [vendored boko](../vendor/boko/VENDORED.md), so a published build would lose its Kindle fixes. Revisit once boko releases them.
