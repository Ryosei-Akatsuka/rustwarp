# Releasing RustWarp

This document is the checklist for cutting a tagged release. The tag is the only
input: pushing `v*` runs [Native Release](../.github/workflows/native-release.yml),
which builds the three native archives and publishes the GitHub Release. The Web
editor is deployed separately from `integration`, so no release step rebuilds or
uploads the Web build.

## What the release contains

| Asset | Platform | Contents |
| --- | --- | --- |
| `rustwarp-macos-arm64.tar.gz` | macOS 12+ on Apple Silicon | `RustWarp.app` with `LICENSE`, `README.md`, `THIRD-PARTY-NOTICES.txt` in `Contents/Resources` |
| `rustwarp-linux-x86_64.tar.gz` | Linux x86_64 | `rustwarp-linux-x86_64/` with the binary, `LICENSE`, `README.md`, `THIRD-PARTY-NOTICES.txt` |
| `rustwarp-windows-x86_64.zip` | Windows x86_64 | `rustwarp-windows-x86_64/` with `rustwarp.exe`, `LICENSE`, `README.md`, `THIRD-PARTY-NOTICES.txt` |
| `SHA256SUMS.txt` | all | SHA-256 for the three archives and the notices file |
| `THIRD-PARTY-NOTICES.txt` | all | GPL-3.0, MPL-2.0, BSD-3-Clause and font notices |

The release body is assembled from the `## [<version>]` section of
[`CHANGELOG.md`](../CHANGELOG.md), plus the download table, install instructions
(including the macOS Gatekeeper step), checksum verification and the license
notice. There is no `.dmg`, `.deb`, `.msi`, auto-updater or code-signing
certificate.

## Before tagging

1. **Version.** `Cargo.toml` `[workspace.package] version` and
   `web/package.json` `version` must be the same number, and the tag must be
   `v<that number>`. The workflow fails the tag if the base version differs
   (a prerelease tag such as `v0.2.0-rc1` still requires `0.2.0` in the
   manifests). Crates inherit `version.workspace = true`, so only the workspace
   line changes. After a version bump, refresh `Cargo.lock` so the workspace
   package versions in it match.
2. **Changelog.** Add a `## [x.y.z] - YYYY-MM-DD` section to `CHANGELOG.md` with
   the user-visible changes since the last tag. The `Release metadata` job on a
   pull request checks that the current version has a section, and the tag fails
   if the section is missing.
3. **Code.** Merge the release prep into `integration` first. Wait for the CI run
   on `integration` to pass and for the Cloudflare Pages deploy to finish, so the
   Web editor at <https://rustwarp.1zworks.com/> matches the tag.
4. **Native build.** Open the release prep as a pull request that touches a native
   path (or the workflow/CHANGELOG); `Native Release` runs the three-OS build
   matrix on that pull request. All three must be green before tagging. This is
   the dry run of the tag path: it compiles, tests, packages and checksums every
   archive, but does not publish.

## Cut the tag

From a clean checkout, tag the commit that is on `integration`:

```sh
git fetch origin
git tag v0.1.0 "$(git rev-parse origin/integration)"
git push origin v0.1.0
```

To tag an explicit commit instead, replace the `rev-parse` argument with the
SHA: `git tag v0.1.0 <sha>`.

Do not move or re-push an existing release tag. If the tag push is wrong, delete
the GitHub Release and the tag together, fix `integration`, and create a new
patch version.

## What the workflow does

`Native Release` starts on the tag push (`on.push.tags: v*`):

1. `Release metadata` checks that `Cargo.toml` and `web/package.json` agree, that
   the tag's base version matches them, and that `CHANGELOG.md` has a section for
   that version. It fails in under a minute, before any build starts.
2. `Native Build` runs on `macos-latest`, `ubuntu-latest` and `windows-latest`.
   Each job installs its native dependencies, runs
   `cargo test --locked -p rw-stage-render -p rw-native-runtime`, builds
   `rw-app` with `--release --locked`, writes `THIRD-PARTY-NOTICES.txt`, packages
   the platform archive and a per-archive `.sha256`, and uploads the artifact.
3. `Publish GitHub Release` downloads all three artifacts, verifies each archive
   against its `.sha256`, writes `SHA256SUMS.txt`, extracts the changelog section,
   and runs `gh release create v0.1.0 --verify-tag`. Tags containing `-` are
   published as prereleases.

The build matrix uses Rust 1.100.0, matching CI. `workflow_dispatch` on a tag can
publish again with `create_release: true`; a plain dispatch only builds.

## Verify the release

Replace `v0.1.0` with the tag.

```sh
gh release view v0.1.0 --repo rbstxt/rustwarp
gh release download v0.1.0 --repo rbstxt/rustwarp --dir /tmp/rustwarp-v0.1.0
cd /tmp/rustwarp-v0.1.0
```

1. **Checksums.** On Linux or macOS verify every line of `SHA256SUMS.txt`:

   ```sh
   sha256sum -c SHA256SUMS.txt       # Linux
   shasum -a 256 -c SHA256SUMS.txt   # macOS
   ```

2. **Archive contents.** Each archive must have the documented root; the macOS
   bundle keeps the three text files in `Contents/Resources`, the other archives
   next to the binary:

   ```sh
   tar -tzf rustwarp-macos-arm64.tar.gz | head
   tar -tzf rustwarp-linux-x86_64.tar.gz
   unzip -l rustwarp-windows-x86_64.zip
   ```

3. **macOS launch and Gatekeeper.** The bundle is ad-hoc signed, not notarized.
   On a clean machine, unpack it, then either right-click `RustWarp.app` → **Open**
   or run:

   ```sh
   xattr -dr com.apple.quarantine /Applications/RustWarp.app
   open /Applications/RustWarp.app
   ```

   Confirm the window opens and the default project renders.

4. **Linux and Windows launch.** Unpack and run `rustwarp` / `rustwarp.exe`.
   Windows SmartScreen may warn because the binary is unsigned; choose
   **More info** → **Run anyway**. Confirm the stage renders and a local `.sb3`
   opens.

5. **Release body.** The notes must start with `## RustWarp v0.1.0`, contain the
   changelog section, the download table, the macOS Gatekeeper note and the
   GPL-3.0 license paragraph.

## If a job fails

- **Build/test failure:** fix `integration`, then cut a new patch tag. The failed
  tag has no release; delete the tag before reusing the version, or bump it.
- **Publish failure after a successful build:** re-run the failed `Publish GitHub
  Release` job from the Actions run. It is idempotent only while no release
  exists, so delete a partial release first.
- **One platform failed:** the other artifacts exist only as workflow artifacts
  (14-day retention); do not hand-publish a partial release.

## README

`README.md` should link this page from its Status section (for example
"Release steps: `docs/release.md`") and repeat the three download names and the
macOS Gatekeeper note in its install text.
