# Working on Simple Video Editor

This folder is the canonical Git checkout for the public repository:
`https://github.com/Gimbuhh/Simple-Video-Editor` (`origin`, default branch `main`).

## Git workflow

- Use this repository for all future work. Inspect status and remotes before editing; preserve unrelated user changes.
- Work on a feature branch and create a pull request before changes enter `main`. Never push directly to `main`, including as an administrator. Wait for the PR checks before merging within the user's authorization.
- Leave PRs open for the user's testing. Merge only after the user confirms testing is complete and approves the merge.
- Enable the tracked push guard with `git config --local core.hooksPath .githooks`. This local guard complements the GitHub ruleset on `main`, which requires a pull request with a passing, up-to-date `build-and-test` check and blocks force pushes and deletion.
- Use meaningful commits for completed requested changes. Push or publish within the user's authorization for that task; do not force-push, rewrite published tags, or replace release assets silently.
- Use Git history instead of new source-backup ZIPs or version-folder copies. Existing ignored local backups can remain.
- Commit source, tests, scripts, authored assets, and documentation. Keep App bundles, release ZIPs, SDK/native downloads, bin/obj, personal recordings, project/recovery files, shortcuts, and verification output ignored.

## Build and verification

- Run scripts from the repository root; see `docs/development.md`.
- `Development/rust/crates/desktop-ui/Cargo.toml` is the authoritative app version after the Rust cutover. Keep README, changelog, release notes, and release metadata consistent. The v1.0.4 C# implementation is restored from its pinned Git commit only for isolated legacy parity tests.
- Run repository checks and core/media checks for relevant changes. Run desktop UI checks for interaction/layout changes; GPU tests require compatible NVIDIA hardware. Report any unavailable checks accurately.
- Preserve original recordings, saved trim boundaries, timeline gaps, and linked audio/video behavior.
- Build the portable app with `Development/scripts/build.ps1 -Zip`. Do not replace a running app or stop the user's editor; use `-OutputName App-Updated` if needed.
- Build and check a test package (portable ZIP and installer) with these commands, in this order. Details are in the "Portable build" and "Installer" sections of `docs/development.md`.

  ```powershell
  ./Development/scripts/build.ps1 -Zip -OutputName App-Updated
  ./Development/scripts/build-installer.ps1 -AppDirectory App-Updated
  ./Development/scripts/test-packaging.ps1
  ./Development/scripts/verify-package.ps1 -OutputName App-Updated
  ./Development/scripts/test-installer.ps1
  ```

  - The build writes `Releases/SimpleVideoEditor-<version>-win-x64-portable.zip` and `SimpleVideoEditor-<version>-win-x64-setup.exe`, each with a `.sha256` file, and removes the previous version's pair there once the new one passes its checks. Published GitHub releases are unaffected.
  - `build-installer.ps1` packages the `App` folder unless `-AppDirectory` names another, so pass the same output as the build.
  - These five commands run without showing editor windows. `test-installer.ps1` installs into a temporary folder for the current user and uninstalls again. It refuses to run while the editor is installed or registered for **Open with** on the account, so it leaves the user's own installation alone; report it as not run there.
  - Checks that show editor windows are `verify-package.ps1 -Desktop`, `test-rust-desktop.ps1`, `test-rust-launch.ps1`, and the measurement and screenshot scripts.
- After verifying a complete App bundle, `Development/scripts/clean.ps1 -BuildTools` removes reproducible build tools without removing the app or source.

## Releases

- Follow `docs/releasing.md`; keep native dependency pins and license notices together.
- Label release versions with a `v` prefix in changelog headings (`## v<version> - <date>`), release titles (`Simple Video Editor v<version>`), and prose. Keep numeric version fields, release-note filenames, and ZIP names unprefixed.
- Generate package names from the authoritative app version: `SimpleVideoEditor-<version>-win-x64-portable.zip`, `SimpleVideoEditor-<version>-win-x64-setup.exe`, and a checksum for each. Local `Releases/` must retain only the current ZIP pair and installer pair; remove older generated packages only after the replacement passes version, layout, and checksum checks. Never infer app version from a filename alone.
- Run `Development/scripts/test-packaging.ps1`, `Development/scripts/test-installer.ps1`, and portable-package verification before a release. Preserve previously published GitHub releases and their assets.
- Keep the release named by `MediaMirrorTag` available: its portable ZIP restores the exact native dependencies if upstream rolling downloads disappear.
- Future tag workflows prepare draft releases. Publish only with user authorization and after verification.
- Create release tags from the merged `main` commit, after the pull request checks pass.
