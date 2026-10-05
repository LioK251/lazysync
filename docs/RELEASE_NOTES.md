lazysync 0.2.8 fixes saved ignore rules reverting during sync.

- Commit changed `.gitignore` rules before stashing other files. This separate ignore-rules commit keeps excluded folders ignored throughout stash cleanup and prevents false recovery failures for ignored nested repositories.
- Clear resolved nested-repository and oversized-file warnings after saving valid ignore rules.
- Preserve other staged files when committing ignore rules. Recovery records retain both the original backup and the HEAD used for the stash, including compatibility with older recovery records.
- Keep existing stashes, recovery backups, and nested repository histories intact. Genuine locked-file failures still pause safely for recovery.

The resizable windows, saved window sizes, Local/Cloud comparison, ignored-file settings, and previous sync safety fixes are included.

Download the Windows x64 .exe installer (or .msi), or the .dmg for your Mac: aarch64 for Apple Silicon and x64 for Intel. Git must be installed and available on PATH.

Installers built without signing secrets are unsigned. This release does not include automatic updates.
