# Releasing

The public repository is [Gimbuhh/Simple-Video-Editor](https://github.com/Gimbuhh/Simple-Video-Editor). The application version in `Development/rust/crates/desktop-ui/Cargo.toml` owns executable metadata, project application-version fields and package names. Preserve previous releases and original project files for rollback; projects saved by v1.1 cannot be opened by v1.0.x.

Review the [release checklist](release-readiness.md) before publishing. It records verified configurations, known limitations and outstanding hardware/accessibility coverage. Merge approval, release tagging and publication are separate steps described below.

## Initial repository upload

The initial upload uses a verified local portable ZIP to bootstrap dependency recovery: push source, attach the ZIP and checksum to a draft `v1.0.0` release targeting that source commit, run Windows checks, and publish after verification. Upstream libmpv uses a rolling release that removes old assets; the retained ZIP serves as the durable dependency mirror without storing native binaries in Git. Its release body comes from `release-notes/1.0.0.md`.

## Subsequent releases

`MediaMirrorTag` in the dependency manifest identifies a release whose ZIP contains those exact pinned native files. Keep that release available, including drafts. When native pins change, preserve a matching new bundle and update the mirror tag; ordinary source-only version changes can keep the existing mirror tag. Setup verifies all restored binaries against the manifest and rejects mismatched bundles.

1. Update the application version, `CHANGELOG.md`, and `release-notes/<version>.md` together. Write release versions as labels with a `v` prefix: changelog headings use `## v<version> - <date>`, release titles use `Simple Video Editor v<version>`, and prose names releases as `v<version>`. The `Cargo.toml` version, release-note filenames and ZIP names stay unprefixed. Keep the README's scope current. Record final user-visible outcomes, rather than intermediate development iterations.
2. Run setup, repository checks, core tests, desktop UI checks, a portable build, and the installer build and checks. Check NVIDIA encoding locally when available. Launch the packaged executable and check Shadowplay alongside a running game when capture compatibility is affected.
3. Commit source and documentation on a feature branch, push that branch, and open a pull request targeting `main`. Keep generated bundles, personal recordings, projects, and verification output outside Git. Direct pushes to `main` are prohibited; enable the local push guard described in the development guide.
4. Leave the PR open for the user's testing and wait for their approval to merge. After PR checks pass and the approved PR is merged, tag the merged `main` commit as `v<version>` and push that tag. The release workflow validates the tag, runs CPU/media checks, builds the portable ZIP, the installer and their checksums, checks the installer, and creates a **draft release** with the committed release notes.
5. Download and check the draft assets, then publish when authorized and ready. The workflow does not publish automatically. If a release already exists for that tag, its assets and description remain untouched; the workflow still validates and builds the tagged source.

Future draft assets are `SimpleVideoEditor-<version>-win-x64-portable.zip`, `SimpleVideoEditor-<version>-win-x64-setup.exe` and a `.sha256` file for each, derived from the authoritative app version. The installer is built from the same verified bundle as the ZIP and is not code-signed. Releases up to v1.2.0 keep their original ZIP name (`SimpleVideoEditor-<version>-win-x64.zip`); the v1.3.0 and v1.3.1 ZIPs and their checksums were renamed to the portable name after publication. Setup's dependency mirror lookup and the local cleanup accept both names. Local `Releases/` contains only the current generated ZIP and installer with their checksums; older local pairs are removed only after the replacement's embedded version, layout and checksum pass verification. CI also exercises these safeguards with `Development/scripts/test-packaging.ps1` and checks silent install, update and uninstall for the current user and for all users with `Development/scripts/test-installer.ps1`. Published release history and the pinned dependency mirror remain available.

Extract the complete ZIP and open `Simple Video Editor.exe`; keep `bin` beside it. Guides and licenses are in `docs`. Dependency restoration accepts versioned and legacy asset names, as well as the original flat ZIP layout and the bin/docs layout introduced in v1.0.2. The `Windows checks` workflow also keeps successful build artifacts briefly for review without creating a release.

Local build scripts do not create GitHub repositories or releases. Repository creation, tag pushes, and publication are separate actions.
