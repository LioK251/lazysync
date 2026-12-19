<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="88" alt="">
  <h1>lazysync</h1>
  <p>Review changes and sync a folder with GitHub from your Windows tray or Mac menu bar.</p>
  <p>
    <a href="https://github.com/LioK251/lazysync/releases/latest"><img src="https://img.shields.io/github/v/release/LioK251/lazysync?style=flat-square&amp;color=39644e" alt="Latest release"></a>
    <a href="https://github.com/LioK251/lazysync/actions/workflows/ci.yml"><img src="https://github.com/LioK251/lazysync/actions/workflows/ci.yml/badge.svg?branch=main" alt="Windows and macOS checks"></a>
    <img src="https://img.shields.io/badge/Windows_%C2%B7_macOS-303030?style=flat-square" alt="Windows and macOS">
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-555?style=flat-square" alt="MIT license"></a>
  </p>
  <p><strong><a href="#download">Download</a></strong> &nbsp; · &nbsp; <a href="#first-sync">First sync</a> &nbsp; · &nbsp; <a href="#recovery">Recovery</a> &nbsp; · &nbsp; <a href="docs/RELEASE_NOTES.md">What's new</a></p>
</div>

[![The Difference checker shows local and cloud TypeScript side by side, with changed words highlighted in green and red.](docs/difference-checker.png)](docs/difference-checker.png)

## Download

| Platform | Installer |
| --- | --- |
| Windows x64 | [Setup EXE](https://github.com/LioK251/lazysync/releases/download/v0.2.10/lazysync_0.2.10_x64-setup.exe) · [MSI](https://github.com/LioK251/lazysync/releases/download/v0.2.10/lazysync_0.2.10_x64_en-US.msi) |
| macOS · Apple silicon | [Download ARM64 DMG](https://github.com/LioK251/lazysync/releases/download/v0.2.10/lazysync_0.2.10_aarch64.dmg) |
| macOS · Intel | [Download x64 DMG](https://github.com/LioK251/lazysync/releases/download/v0.2.10/lazysync_0.2.10_x64.dmg) |

Install [Git](https://git-scm.com/downloads) first. On Windows, run the installer. On macOS, open the disk image and drag lazysync to Applications. Unsigned builds may trigger a system warning. Check the [official release](https://github.com/LioK251/lazysync/releases/latest) before installing.

## First sync

<a href="docs/flyout.png"><img align="right" width="270" src="docs/flyout.png" alt="Compact lazysync window showing the branch, pending edits and Sync Now button"></a>

1. **Connect GitHub.** Open Settings, paste a personal access token and confirm your device name and commit identity.
2. **Choose a folder.** Clone a repository into an empty folder, connect an existing checkout or create a personal private repository.
3. **Review changes.** Check ignored files in Settings. Open the Difference checker to see what differs from GitHub.
4. **Select Sync Now.** lazysync fetches incoming changes, integrates them, commits local edits and verifies the push.

Automatic sync starts off. Enable it after file changes or after 30 seconds of inactivity. Only the selected repository is watched.

<br clear="right">

<details>
<summary><strong>Token permissions and storage</strong></summary>

For a fine-grained token, select the repositories you want to sync. Give **Contents** read and write access and **Metadata** read access. Creating a private repository also requires **Administration** read and write access. Add the new repository to your token's selection if needed. A classic token needs `repo` for private repositories.

The token stays in Windows Credential Manager or macOS Keychain. You can replace it in Settings during recovery. See [GitHub's repository creation permissions](https://docs.github.com/en/rest/repos/repos#create-a-repository-for-the-authenticated-user).

</details>

## Review changes

- **Compare local files with GitHub.** The left pane shows additions in green and the right pane shows removals in red. Inline highlights pinpoint changed words. Switch among 242 bundled syntax languages or plain text.
- **Find a change.** Search filenames and folders across the entire comparison, 100 results at a time. Use the arrow buttons or <kbd>Alt</kbd> / <kbd>Option</kbd> + <kbd>↑</kbd> or <kbd>↓</kbd> to jump between changes.
- **Keep your place.** The checker remembers its own size. Open the sync panel from the toolbar to check status. Press <kbd>Esc</kbd> to dismiss the panel, then again to return to the compact window.

The checker fetches the cloud branch on open and pins that commit until you refresh. It includes unpushed commits and non-ignored untracked files. Local files are read when selected. Previews are read-only and limited to 64 KiB per side. Binary files show sizes instead of text.

## Recovery

A clean sync copies **zero files** and still checks for incoming changes. When you edit files, lazysync temporarily saves the changed files before modifying the checkout. Git keeps committed history and staged versions. Once the remote contains the pushed commit and sync completion is saved, lazysync removes that operation's temporary copies. Older backup folders, conflict copies and your own stashes stay intact.

If sync stops, open **Review recovery**. Automatic sync pauses while recovery is pending.

| Situation | What to do |
| --- | --- |
| Initial backup stopped | **Cancel interrupted backup** appears when lazysync verifies that checkout changes had not started. Your files and saved copies stay in place. Review changes before starting a new sync. |
| A step can safely resume | Choose **Continue Sync** to retry the verified step. |
| Files conflict | Compare both versions. Keep Local, Accept Remote or resolve in an editor, then continue. |
| A local Git operation is uncertain | Preserve your work, inspect Git status, backup references and the saved stash, then reconcile in a Git client before choosing **Finish Recovery**. |

Cancellation and manual completion leave automatic sync off. Avoid editing files or running another Git operation during sync. Keep `recovery.json` and recovery folders private and intact.

<details>
<summary><strong>Ignored files and repository limits</strong></summary>

Use **Settings → Repository settings · ignored files** or select ignored files when creating a private repository. Browse paths, apply presets or edit one pattern per line. Saving preserves rules outside the lazysync section of `.gitignore`. Reload if another program edits that file.

Ignore rules apply to untracked files. To stop tracking an existing file, review the change in a Git client. Sync blocks included files larger than 100 MiB before staging or uploading. Exclude generated folders and nested repositories, and keep their own Git histories intact.

lazysync supports regular full GitHub.com HTTPS checkouts with one active branch and upstream. Existing origins must match the selected repository. Changing branches outside the app pauses sync until you reconfirm in Settings. For a remote with existing history, clone it before copying in local files.

Linked worktrees, bare or shallow clones, submodules, active hooks, content filters including Git LFS, and mandatory commit signing are unsupported. History shows 20 commits per page and up to 200 files per commit diff.

</details>

<details>
<summary><strong>How sync protects your work</strong></summary>

The worker checks branch, upstream, identity, remote access and included files. It journals progress, preserves the original commit and any distinct staged tree under `refs/lazysync/backups/<operation>/`, and uses an operation-specific stash for pending work on an existing branch. It fast-forwards or rebases, restores local changes and pushes without force. A rejected push can trigger up to two fetch and rebase retries. Empty syncs create no commit.

Fingerprints check for unexpected edits at step boundaries. The app drops only its own stash after verification. Interrupted, failed and unresolved operations keep their recovery data. Conflict versions are saved separately.

Settings, window preferences and the recovery journal live in `%APPDATA%\app.lazysync.desktop` on Windows and `~/Library/Application Support/app.lazysync.desktop` on macOS. File copies live under `recovery/<operation>/`. Credentials are stored separately in the OS vault.

The compact window starts at 300 × 360. Resize either view by its edges or focus the lower-right grip and use the arrow keys. Hold Shift for larger steps. Closing hides the app. Reopen from the tray, menu bar or Dock, and use the tray menu to quit.

</details>

## Development

<details>
<summary><strong>Build, test and package from source</strong></summary>

lazysync uses Tauri 2, Rust, libgit2, Svelte 5, TypeScript and Tailwind CSS 4.

Install Node.js 22.12+ (24 recommended), Rust stable, and Git. Windows also requires Visual Studio C++ Build Tools and WebView2; macOS requires Xcode Command Line Tools. Follow [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
npm ci
npm run tauri dev
```

`npm run dev` serves the frontend only. `http://127.0.0.1:1420/?preview` is an explicit development fixture; preview commands cannot modify real repositories. Production builds require the native bridge.

### Validate and package

```sh
npm run test:rust
npm run check
npm test
npm run build
npm run desktop:check
npx playwright install chromium
npm run test:ui
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

Rust tests use temporary checkouts and bare remotes; GitHub requests use a local mock HTTP server. They cover initial/clean sync, ignored/untracked/deleted files, divergence, saved stashes, text/binary/delete conflicts, concurrent pushes, branch/external changes, recovery boundaries, private creation, pagination, error redaction, and selection persistence. Playwright covers flyout controls and keyboard/modal behavior with development fixtures.

Use `npm run tauri build -- --bundles nsis,msi` on Windows or `npm run tauri build -- --bundles dmg` on macOS. Bundles appear in `src-tauri/target/release/bundle`.

Tag `v0.2.10` to run release CI. It verifies the version, creates a draft release, builds Windows x64 `.exe`/`.msi` and Apple Silicon/Intel `.dmg`, attaches artifacts, and publishes only after every platform succeeds. Repository visibility is unchanged. See [Tauri distribution](https://v2.tauri.app/distribute/) and [Tauri GitHub Action](https://github.com/tauri-apps/tauri-action).

### Optional signing

For macOS, add GitHub Actions secrets `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (app-specific), and `APPLE_TEAM_ID` for signing/notarization. Without them, builds are unsigned.

Windows Authenticode requires your certificate/provider. Add a secret-backed signing step or Tauri `bundle.windows.signCommand` override in a protected CI environment; keep certificate passwords outside source/configuration. See [Windows signing](https://v2.tauri.app/distribute/sign/windows/).

</details>

Released under the [MIT License](LICENSE).
