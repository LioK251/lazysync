# lazysync 0.2.10

- Sync now copies only changed files. A clean checkout creates no file copies. After GitHub verification, lazysync removes temporary copies from that successful sync. Older backups, interrupted work, conflict copies and Git history stay intact.
- The compact window now starts at 300 × 360. Both views remember their own size. This upgrade resets the compact size once and keeps your saved checker dimensions.
- The Difference checker uses the full window by default. Toggle the sync panel to check status without leaving your comparison.
- See why sync paused and which step needs attention. Cancel an interrupted initial backup without changing your files, stashes or backup copies. Automatic sync stays off until you turn it back on.
- Windows backups support long paths. The app reports backup progress and identifies files it cannot copy.
- Windows and macOS now use normal window stacking. Native macOS controls share the app header.
- Search all differences in batches of 100. Jump between changes with Alt/Option + Up or Down, compare highlighted words and choose from 242 offline syntax languages.
- Commit previews now use the historical file type even when the current working file is binary.

## Install

Choose the Windows x64 setup EXE or MSI, or the DMG for your Mac's processor. Git is required. Windows builds are unsigned. macOS signing depends on configured release credentials.

[Setup, recovery and screenshots](https://github.com/LioK251/lazysync#first-sync)
