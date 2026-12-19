use crate::{
    git,
    models::*,
    storage::{atomic_write, Storage},
};
use git2::{Oid, Repository};
use std::{fs, path::Path};

pub struct SyncEngine<'a> {
    pub storage: &'a Storage,
    pub settings: &'a Settings,
    pub token: &'a str,
}
impl SyncEngine<'_> {
    pub fn start(&self, m: &RepositoryMapping, mut emit: impl FnMut(&str)) -> Result<()> {
        if self.storage.journal()?.is_some() {
            return Err(paused("An interrupted sync needs recovery."));
        }
        let r = git::open(&m.folder)?;
        git::preflight(&r, m, false)?;
        git::validate_upload_files(&r)?;
        self.identity()?;
        let id = uuid::Uuid::new_v4().to_string();
        let j = Recovery {
            version: 1,
            operation_id: id.clone(),
            repository_id: m.remote.id.clone(),
            folder: m.folder.clone(),
            branch: m.branch.clone(),
            phase: "backup".into(),
            original_head: git::head(&r),
            backup_ref: format!("refs/lazysync/backups/{id}/original"),
            stash_oid: None,
            stash_base_head: None,
            expected: git::fingerprint(&r)?,
            in_flight: false,
            retries: 0,
            conflicts: vec![],
            completed: false,
            temporary_copies: true,
            last_error: None,
        };
        self.storage.save_journal(&j)?;
        self.run(m, j, &mut emit)
    }
    pub fn resume(&self, m: &RepositoryMapping, mut emit: impl FnMut(&str)) -> Result<()> {
        let mut j = self
            .storage
            .journal()?
            .ok_or_else(|| paused("No recovery operation exists."))?;
        if !matches_checkout(&j, m) {
            return Err(paused("Recovery belongs to a different checkout."));
        }
        let r = git::open(&m.folder)?;
        git::preflight(&r, m, recovering_rebase(&r, &j))?;
        if j.conflicts.iter().any(|c| !c.resolved) || r.index()?.has_conflicts() {
            return Err(paused("Resolve every file before continuing."));
        }
        self.identity()?;
        if j.in_flight {
            // A stash can be reconciled by its unique operation marker without guessing.
            if j.phase == "stash" {
                let mut r = git::open(&m.folder)?;
                if let Some(oid) = operation_stash(&mut r, &j.operation_id)? {
                    j.stash_oid = Some(oid);
                    self.storage.save_journal(&j)?;
                    if git::dirty(&r)?
                        || git::head(&r).as_ref()
                            != j.stash_base_head.as_ref().or(j.original_head.as_ref())
                    {
                        return Err(paused("The saved stash did not leave a clean, unchanged checkout. Preserve and reconcile your files in your Git client before using Finish Recovery."));
                    }
                    j.phase = "fetch".into();
                    j.expected = git::fingerprint(&r)?;
                    j.in_flight = false;
                    self.storage.save_journal(&j)?;
                }
            }
            if j.in_flight
                && (j.phase == "integrate" || j.phase == "retryIntegrate")
                && !j.conflicts.is_empty()
            {
                self.check(&r, &j)?;
                git::command(
                    Path::new(&j.folder),
                    &["rebase", "--continue"],
                    Some(self.settings),
                )
                .or_else(|e| self.capture_error(&r, &mut j, e))?;
                let next = if j.phase == "retryIntegrate" {
                    "push"
                } else {
                    "apply"
                };
                j.conflicts.clear();
                self.finish_step(&r, &mut j, next)?;
            } else if j.in_flight && j.phase == "apply" && !j.conflicts.is_empty() {
                self.check(&r, &j)?;
                j.conflicts.clear();
                self.finish_step(&r, &mut j, "commit")?;
            } else if j.in_flight && repeatable(&j.phase) {
                // These steps are safe to repeat; push acceptance is independently verified.
                j.in_flight = false;
                self.storage.save_journal(&j)?;
            } else if j.in_flight {
                return Err(AppError::new("ambiguousRecovery", "The app stopped during a local Git change. Automatic replay is paused.", "Inspect the journal, backup references, and saved stash in your Git client. Use Finish Recovery after preserving and reconciling your files."));
            }
        }
        self.run(m, j, &mut emit)
    }
    fn identity(&self) -> Result<()> {
        if self.settings.commit_name.trim().is_empty()
            || !self.settings.commit_email.contains('@')
            || self.settings.device_name.trim().is_empty()
        {
            return Err(AppError::new(
                "identity",
                "Set a device name and commit identity.",
                "Complete Settings before syncing.",
            ));
        }
        Ok(())
    }
    fn check(&self, r: &Repository, j: &Recovery) -> Result<()> {
        if git::fingerprint(r)? != j.expected {
            return Err(AppError::new("externalChange", "Files, the index, or HEAD changed outside this sync.", "Review the changes in your Git client and finish recovery. Automation remains paused."));
        }
        Ok(())
    }
    fn begin_step(&self, r: &Repository, j: &mut Recovery) -> Result<()> {
        self.check(r, j)?;
        j.last_error = None;
        j.in_flight = true;
        self.storage.save_journal(j)
    }
    fn finish_step(&self, r: &Repository, j: &mut Recovery, next: &str) -> Result<()> {
        j.expected = git::fingerprint(r)?;
        j.phase = next.into();
        j.in_flight = false;
        self.storage.save_journal(j)
    }
    fn run(
        &self,
        m: &RepositoryMapping,
        mut j: Recovery,
        emit: &mut impl FnMut(&str),
    ) -> Result<()> {
        let mut r = git::open(&m.folder)?;
        loop {
            emit(&j.phase);
            self.begin_step(&r, &mut j)?;
            match j.phase.as_str() {
                "backup" => {
                    let original = j.original_head.as_deref().map(Oid::from_str).transpose()?;
                    if let Some(oid) = original {
                        preserve_ref(&r, &j.backup_ref, oid)?;
                    }
                    // A staged version can differ from both HEAD and the file on disk.
                    // Keep its Git tree reachable after the app stash is dropped.
                    let mut index = r.index()?;
                    if !index.is_empty() {
                        let staged = index.write_tree()?;
                        let base = original
                            .map(|id| r.find_commit(id).map(|c| c.tree_id()))
                            .transpose()?;
                        if Some(staged) != base {
                            preserve_ref(
                                &r,
                                &format!("refs/lazysync/backups/{}/index", j.operation_id),
                                staged,
                            )?;
                        }
                    }
                    // Preserve raw pending files even on an unborn branch before any Git mutation.
                    let paths = git::pending_files(Path::new(&m.folder))?;
                    let total = paths.len();
                    let folder = self.storage.original_files(&j)?;
                    for (i, name) in paths.iter().enumerate() {
                        let copy = || -> Result<()> {
                            let from = git::safe_path(Path::new(&m.folder), name)?;
                            let to = git::safe_path(&folder, name)?;
                            match fs::metadata(&from) {
                                Ok(meta) if meta.is_file() => {
                                    if to.try_exists()? {
                                        if !to.is_file() || fs::read(&to)? != fs::read(&from)? {
                                            return Err(paused(
                                                "The partial backup differs from the current file.",
                                            ));
                                        }
                                    } else {
                                        atomic_write(&to, &fs::read(&from)?)?;
                                    }
                                }
                                Ok(_) => (),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                                Err(e) => return Err(e.into()),
                            }
                            Ok(())
                        };
                        copy().map_err(|e| AppError::new("backupFailed", format!("Could not back up {name}. {}", e.message), "Check permissions, available space and open files. Retry the backup or cancel it to review your files."))?;
                        if i % 25 == 0 || i + 1 == total {
                            emit(&format!(
                                "backup:Backing up changed files · {} / {total}",
                                i + 1
                            ));
                        }
                    }
                    self.check(&r, &j)?;
                    j.phase = "ignoreCommit".into();
                    j.in_flight = false;
                    self.storage.save_journal(&j)?;
                }
                "ignoreCommit" => {
                    // Keep effective ignores in HEAD so stash cleanup cannot expose excluded files.
                    let root = Path::new(&m.folder);
                    if git::head(&r).is_some()
                        && (!git::command(
                            root,
                            &[
                                "diff",
                                "--no-ext-diff",
                                "--no-textconv",
                                "HEAD",
                                "--name-only",
                                "--",
                                ".gitignore",
                            ],
                            None,
                        )?
                        .is_empty()
                            || !git::command(
                                root,
                                &[
                                    "ls-files",
                                    "--others",
                                    "--exclude-standard",
                                    "--",
                                    ".gitignore",
                                ],
                                None,
                            )?
                            .is_empty())
                    {
                        let before = git::worktree_fingerprint(&r)?;
                        git::command(root, &["add", "-A", "--", ".gitignore"], None)?;
                        if git::worktree_fingerprint(&r)? != before {
                            return Err(paused("Files changed while saving ignore rules. Review recovery before continuing."));
                        }
                        git::command(
                            root,
                            &[
                                "commit",
                                "--only",
                                "-m",
                                &format!(
                                    "Save ignore rules from {}\n\nOperation: {}\n",
                                    self.settings.device_name, j.operation_id
                                ),
                                "--",
                                ".gitignore",
                            ],
                            Some(self.settings),
                        )?;
                        if git::worktree_fingerprint(&r)? != before {
                            return Err(paused("Files changed while committing ignore rules. The commit and recovery backups are preserved."));
                        }
                    }
                    j.stash_base_head = git::head(&r);
                    self.finish_step(&r, &mut j, "stash")?;
                }
                "stash" => {
                    if git::head(&r).is_some() && git::dirty(&r)? {
                        // Native Git tolerates a process using a nested directory as its cwd.
                        // libgit2 tries to remove its nonempty parent and fails on Windows.
                        let saved = git::command(
                            Path::new(&m.folder),
                            &[
                                "stash",
                                "push",
                                "--include-untracked",
                                "--message",
                                &format!("lazysync {}", j.operation_id),
                            ],
                            Some(self.settings),
                        );
                        // Git can create the stash before failing to clean up locked files.
                        j.stash_oid = operation_stash(&mut r, &j.operation_id)?;
                        self.storage.save_journal(&j)?;
                        if saved.is_err()
                            || j.stash_oid.is_none()
                            || git::head(&r).as_ref()
                                != j.stash_base_head.as_ref().or(j.original_head.as_ref())
                            || git::dirty(&r)?
                        {
                            return Err(AppError::new(
                                "stashFailed",
                                "Git could not safely save and clear local changes.",
                                "Close programs using files in this repository. Review the saved stash and recovery backups in your Git client, preserve and reconcile your files, then use Finish Recovery before retrying. Backups remain available.",
                            ));
                        }
                    }
                    self.finish_step(&r, &mut j, "fetch")?;
                }
                "fetch" => {
                    git::fetch_with_progress(&r, &m.branch, self.token, &mut *emit)?;
                    self.check(&r, &j)?;
                    self.finish_step(&r, &mut j, "integrate")?;
                }
                "integrate" | "retryIntegrate" => {
                    let retry = j.phase == "retryIntegrate";
                    if let Ok(up) = r.refname_to_id(&format!("refs/remotes/origin/{}", m.branch)) {
                        validate_incoming(&r, up)?;
                        if git::head(&r).is_none() && git::dirty(&r)? {
                            j.in_flight = false;
                            self.storage.save_journal(&j)?;
                            return Err(paused("An unborn checkout has files and the remote already has history. Clone the remote into an empty folder and copy your files there."));
                        }
                        if let Some(h) = git::head(&r) {
                            let h = Oid::from_str(&h)?;
                            if h != up {
                                let (ahead, behind) = r.graph_ahead_behind(h, up)?;
                                if behind > 0 {
                                    r.reference(
                                        &format!(
                                            "refs/lazysync/backups/{}/before-rebase-{}",
                                            j.operation_id, j.retries
                                        ),
                                        h,
                                        false,
                                        "preserve commits before rebase",
                                    )
                                    .or_else(|e| {
                                        if e.code() == git2::ErrorCode::Exists {
                                            r.find_reference(&format!(
                                                "refs/lazysync/backups/{}/before-rebase-{}",
                                                j.operation_id, j.retries
                                            ))
                                        } else {
                                            Err(e)
                                        }
                                    })?;
                                    let args = if ahead == 0 {
                                        vec!["merge", "--ff-only", "--no-edit", "--"]
                                    } else {
                                        vec!["rebase"]
                                    };
                                    let target = up.to_string();
                                    let mut args = args;
                                    args.push(&target);
                                    if let Err(e) = git::command(
                                        Path::new(&m.folder),
                                        &args,
                                        Some(self.settings),
                                    ) {
                                        return self.capture_error(&r, &mut j, e);
                                    }
                                }
                            }
                        } else {
                            git::command(
                                Path::new(&m.folder),
                                &["merge", "--ff-only", "--no-edit", &up.to_string()],
                                Some(self.settings),
                            )?;
                        }
                    }
                    self.finish_step(&r, &mut j, if retry { "push" } else { "apply" })?;
                }
                "apply" => {
                    if let Some(oid) = &j.stash_oid {
                        stash_index(&mut r,oid)?.ok_or_else(|| paused("The saved app stash is missing. Restore it from the recovery backup before continuing."))?;
                        if let Err(e) =
                            git::command(Path::new(&m.folder), &["stash", "apply", oid], None)
                        {
                            return self.capture_error(&r, &mut j, e);
                        }
                    }
                    self.finish_step(&r, &mut j, "commit")?;
                }
                "commit" => {
                    if git::dirty(&r)? {
                        let before = git::worktree_fingerprint(&r)?;
                        git::command(Path::new(&m.folder), &["add", "-A", "--", "."], None)?;
                        if git::worktree_fingerprint(&r)? != before {
                            return Err(paused(
                                "Files changed while staging. Review recovery before continuing.",
                            ));
                        }
                        let mut index = r.index()?;
                        index.read(true)?;
                        let tree_oid = index.write_tree()?;
                        let tree = r.find_tree(tree_oid)?;
                        let parent = r.head().ok().and_then(|h| h.peel_to_commit().ok());
                        if parent.as_ref().is_none_or(|p| p.tree_id() != tree_oid) {
                            let time = chrono::Local::now();
                            let sig = git2::Signature::now(
                                &self.settings.commit_name,
                                &self.settings.commit_email,
                            )?;
                            r.commit(
                                Some("HEAD"),
                                &sig,
                                &sig,
                                &format!(
                                    "Sync from {} - {}\n\nTimezone: {}\nOperation: {}\n",
                                    self.settings.device_name,
                                    time.format("%Y-%m-%d %H:%M"),
                                    time.format("%:z"),
                                    j.operation_id
                                ),
                                &tree,
                                &parent.iter().collect::<Vec<_>>(),
                            )?;
                        }
                        if git::worktree_fingerprint(&r)? != before {
                            return Err(paused("Files changed while committing. The local commit and recovery backups are preserved."));
                        }
                    }
                    self.finish_step(&r, &mut j, "push")?;
                }
                "push" => {
                    if git::head(&r).is_some() {
                        if let Err(e) =
                            git::push_with_progress(&r, &m.branch, self.token, &mut *emit)
                        {
                            if e.code == "pushRejected" && j.retries < 2 {
                                self.check(&r, &j)?;
                                git::fetch_with_progress(&r, &m.branch, self.token, &mut *emit)?;
                                self.check(&r, &j)?;
                                j.retries += 1;
                                self.finish_step(&r, &mut j, "retryIntegrate")?;
                                continue;
                            }
                            return Err(e);
                        }
                    }
                    self.check(&r, &j)?;
                    self.finish_step(&r, &mut j, "verify")?;
                }
                "verify" => {
                    if let Some(head) = git::head(&r) {
                        git::fetch_with_progress(&r, &m.branch, self.token, &mut *emit)?;
                        self.check(&r, &j)?;
                        let upstream =
                            r.refname_to_id(&format!("refs/remotes/origin/{}", m.branch))?;
                        let h = Oid::from_str(&head)?;
                        if upstream != h && !r.graph_descendant_of(upstream, h)? {
                            return Err(paused("Push acceptance could not be verified. Local commits and backups are preserved."));
                        }
                    }
                    self.finish_step(&r, &mut j, "cleanup")?;
                }
                "cleanup" => {
                    if let Some(oid) = &j.stash_oid {
                        if let Some(idx) = stash_index(&mut r, oid)? {
                            r.stash_drop(idx)?;
                        }
                    }
                    j.completed = true;
                    j.in_flight = false;
                    self.storage.save_journal(&j)?;
                    if j.temporary_copies
                        && git::head(&r).is_some()
                        && self.storage.remove_verified_copies(&j).is_err()
                    {
                        emit("idle:Synced. Temporary copies could not be removed.");
                    } else {
                        emit("idle");
                    }
                    return Ok(());
                }
                _ => return Err(paused("Unrecognized recovery phase.")),
            }
        }
    }
    fn capture_error<T>(&self, r: &Repository, j: &mut Recovery, error: AppError) -> Result<T> {
        let mut captured = vec![];
        let folder = self.storage.conflict_folder(j)?;
        let mut index = r.index()?;
        index.read(true)?;
        for conflict in index.conflicts()? {
            let c = conflict?;
            let name = c
                .our
                .as_ref()
                .or(c.their.as_ref())
                .or(c.ancestor.as_ref())
                .map(|e| String::from_utf8_lossy(&e.path).into_owned())
                .ok_or_else(|| paused("Conflict has no path."))?;
            // During rebase and stash apply, stage 3 contains our saved local version.
            let local = c.their.as_ref().map(|e| r.find_blob(e.id)).transpose()?;
            let remote = c.our.as_ref().map(|e| r.find_blob(e.id)).transpose()?;
            let stem = format!("{:x}", sha2::Sha256::digest(name.as_bytes()));
            atomic_write(
                &folder.join(format!("{stem}.protected")),
                git::fingerprint_except(r, &name)?.as_bytes(),
            )?;
            for (label, entry) in [("local", c.their.as_ref()), ("remote", c.our.as_ref())] {
                if let Some(entry) = entry {
                    atomic_write(
                        &folder.join(format!("{stem}.{label}.mode")),
                        entry.mode.to_string().as_bytes(),
                    )?;
                }
            }
            for (label, blob) in [("local", local.as_ref()), ("remote", remote.as_ref())] {
                if let Some(b) = blob {
                    atomic_write(&folder.join(format!("{stem}.{label}")), b.content())?;
                }
            }
            let binary = local
                .as_ref()
                .is_some_and(|b| b.is_binary() || std::str::from_utf8(b.content()).is_err())
                || remote
                    .as_ref()
                    .is_some_and(|b| b.is_binary() || std::str::from_utf8(b.content()).is_err());
            let preview = |blob: Option<&git2::Blob>| {
                blob.map(|b| {
                    if binary {
                        "Binary file — preview unavailable".into()
                    } else {
                        String::from_utf8_lossy(&b.content()[..b.size().min(65536)]).into_owned()
                    }
                })
            };
            captured.push(Conflict {
                path: name,
                local: preview(local.as_ref()),
                remote: preview(remote.as_ref()),
                binary,
                truncated: local.as_ref().is_some_and(|b| b.size() > 65536)
                    || remote.as_ref().is_some_and(|b| b.size() > 65536),
                resolved: false,
            });
        }
        j.conflicts = captured;
        j.expected = git::fingerprint(r)?;
        self.storage.save_journal(j)?;
        if !j.conflicts.is_empty() {
            Err(AppError::new(
                "conflicts",
                "Local and remote changes overlap.",
                "Resolve each file, then select Continue Sync.",
            ))
        } else {
            Err(error)
        }
    }
}
use sha2::Digest;
pub fn resolve(storage: &Storage, path: &str, choice: &str) -> Result<()> {
    let mut j = storage
        .journal()?
        .ok_or_else(|| paused("No interrupted sync exists."))?;
    let r = git::open(&j.folder)?;
    if git::fingerprint(&r)? != j.expected && choice != "edited" {
        return Err(paused(
            "The checkout changed while resolving conflicts. Review it in your Git client.",
        ));
    }
    let c = j
        .conflicts
        .iter()
        .find(|c| c.path == path && !c.resolved)
        .cloned()
        .ok_or_else(|| paused("Conflict not found."))?;
    if choice == "edited" {
        let stem = format!("{:x}", sha2::Sha256::digest(path.as_bytes()));
        let protected = fs::read_to_string(
            storage
                .conflict_folder(&j)?
                .join(format!("{stem}.protected")),
        )?;
        if protected != git::fingerprint_except(&r, path)? {
            return Err(paused("Other files, HEAD, or the index changed while editing this conflict. Review recovery in your Git client."));
        }
        let p = git::safe_path(Path::new(&j.folder), path)?;
        if p.is_file()
            && fs::read_to_string(&p).is_ok_and(|s| {
                s.lines()
                    .any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> "))
            })
        {
            return Err(paused("Conflict markers remain in this file."));
        }
        git::command(Path::new(&j.folder), &["add", "-A", "--", path], None)?;
    } else {
        let local = match choice {
            "local" => true,
            "remote" => false,
            _ => return Err(paused("Invalid resolution choice.")),
        };
        let exists = if local {
            c.local.is_some()
        } else {
            c.remote.is_some()
        };
        let stem = format!("{:x}", sha2::Sha256::digest(path.as_bytes()));
        let bytes = if exists {
            Some(fs::read(storage.conflict_folder(&j)?.join(format!(
                "{stem}.{}",
                if local { "local" } else { "remote" }
            )))?)
        } else {
            None
        };
        let label = if local { "local" } else { "remote" };
        let mode = if bytes.is_some() {
            fs::read_to_string(
                storage
                    .conflict_folder(&j)?
                    .join(format!("{stem}.{label}.mode")),
            )?
            .parse::<u32>()
            .unwrap_or(0o100644)
        } else {
            0
        };
        if mode == 0o120000 {
            return Err(paused(
                "Resolve symbolic-link conflicts in your Git client.",
            ));
        }
        git::write_resolution(&r, path, bytes.as_deref())?;
        #[cfg(unix)]
        if bytes.is_some() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                git::safe_path(Path::new(&j.folder), path)?,
                fs::Permissions::from_mode(if mode & 0o111 != 0 { 0o755 } else { 0o644 }),
            )?;
            git::command(Path::new(&j.folder), &["add", "--", path], None)?;
        }
    }
    j.conflicts
        .iter_mut()
        .find(|c| c.path == path)
        .unwrap()
        .resolved = true;
    j.expected = git::fingerprint(&r)?;
    for conflict in j.conflicts.iter().filter(|c| !c.resolved) {
        let stem = format!("{:x}", sha2::Sha256::digest(conflict.path.as_bytes()));
        atomic_write(
            &storage
                .conflict_folder(&j)?
                .join(format!("{stem}.protected")),
            git::fingerprint_except(&r, &conflict.path)?.as_bytes(),
        )?;
    }
    storage.save_journal(&j)
}
fn preserve_ref(r: &Repository, name: &str, oid: Oid) -> Result<()> {
    match r.reference(name, oid, false, "lazysync recovery backup") {
        Ok(_) => Ok(()),
        Err(e) if e.code() == git2::ErrorCode::Exists && r.refname_to_id(name)? == oid => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn matches_checkout(j: &Recovery, m: &RepositoryMapping) -> bool {
    j.repository_id == m.remote.id
        && crate::paths::same_folder(&j.folder, &m.folder)
        && j.branch == m.branch
}
fn repeatable(phase: &str) -> bool {
    matches!(phase, "fetch" | "push" | "verify" | "cleanup" | "backup")
}
fn recovering_rebase(r: &Repository, j: &Recovery) -> bool {
    j.in_flight
        && matches!(j.phase.as_str(), "integrate" | "retryIntegrate")
        && !j.conflicts.is_empty()
        && (r.path().join("rebase-merge").exists() || r.path().join("rebase-apply").exists())
}
pub fn verify_manual_finish(j: &Recovery) -> Result<Repository> {
    let r = git::open(&j.folder)?;
    if r.state() != git2::RepositoryState::Clean
        || r.index()?.has_conflicts()
        || r.path().join("index.lock").try_exists()?
    {
        return Err(paused(
            "Finish the Git operation and resolve all conflicts in your Git client first.",
        ));
    }
    Ok(r)
}
pub fn verify_cancel(j: &Recovery, m: &RepositoryMapping) -> Result<()> {
    if j.phase != "backup"
        || !matches_checkout(j, m)
        || j.completed
        || j.retries != 0
        || !j.conflicts.is_empty()
        || j.stash_oid.is_some()
        || j.stash_base_head.is_some()
        || j.backup_ref != format!("refs/lazysync/backups/{}/original", j.operation_id)
    {
        return Err(paused(
            "Only an interrupted initial backup can be cancelled.",
        ));
    }
    let mut r = verify_manual_finish(j)?;
    let backup_ok = match r.refname_to_id(&j.backup_ref) {
        Ok(oid) => Some(oid.to_string()) == j.original_head,
        Err(e) if e.code() == git2::ErrorCode::NotFound => true,
        Err(e) => return Err(e.into()),
    };
    if !backup_ok
        || git::branch(&r)? != j.branch
        || git::head(&r) != j.original_head
        || operation_stash(&mut r, &j.operation_id)?.is_some()
    {
        return Err(paused(
            "The checkout, backup reference or saved stash needs manual review.",
        ));
    }
    Ok(())
}
pub fn recovery_status(j: Recovery, m: &RepositoryMapping) -> Result<RecoveryStatus> {
    if !matches_checkout(&j, m) {
        return Err(paused("Recovery belongs to a different checkout."));
    }
    let mut r = git::open(&j.folder)?;
    let mut can_cancel = false;
    let (can_resume, reason) = if j.conflicts.iter().any(|c| !c.resolved) {
        (
            false,
            "Choose a version for each conflict before continuing.",
        )
    } else if r.index()?.has_conflicts()
        || r.path().join("index.lock").try_exists()?
        || (r.state() != git2::RepositoryState::Clean && !recovering_rebase(&r, &j))
    {
        (
            false,
            "Another Git operation or unresolved conflict needs attention.",
        )
    } else if j.phase == "backup" {
        can_cancel = verify_cancel(&j, m).is_ok();
        if !can_cancel {
            (false, "The branch, backup or saved stash could not be verified. Review your checkout in Git.")
        } else if git::fingerprint(&r).is_ok_and(|fp| fp == j.expected) {
            (
                true,
                "The checkout is unchanged. You can resume the backup or cancel it.",
            )
        } else {
            (false, "Files or the Git index changed or could not be verified. Cancel the interrupted backup to review your current files.")
        }
    } else if j.in_flight && j.phase == "stash" {
        if operation_stash(&mut r, &j.operation_id)?.is_some()
            && !git::dirty(&r)?
            && git::head(&r).as_ref() == j.stash_base_head.as_ref().or(j.original_head.as_ref())
        {
            (
                true,
                "The saved changes were found. Resume to fetch the cloud version.",
            )
        } else {
            (false, "The saved changes could not be verified. Inspect your stash and working files in Git.")
        }
    } else if j.in_flight
        && !repeatable(&j.phase)
        && (j.conflicts.is_empty() || (j.phase != "apply" && !recovering_rebase(&r, &j)))
    {
        (false, "A local Git change was interrupted. Verify your files and saved stash in Git before finishing recovery.")
    } else if git::fingerprint(&r)? != j.expected {
        (
            false,
            "Files, the index or HEAD changed. Reconcile your files and any saved stash in Git.",
        )
    } else {
        (
            true,
            "The checkout matches the saved step. Continue to resume syncing.",
        )
    };
    Ok(RecoveryStatus {
        operation_id: j.operation_id,
        phase: j.phase,
        can_cancel,
        can_resume,
        reason: reason.into(),
        conflicts: j.conflicts,
        error: j.last_error,
    })
}
fn operation_stash(r: &mut Repository, operation_id: &str) -> Result<Option<String>> {
    let marker = format!(": lazysync {operation_id}");
    let mut found = None;
    r.stash_foreach(|_, message, oid| {
        if message.ends_with(&marker) {
            found = Some(oid.to_string());
            return false;
        }
        true
    })?;
    Ok(found)
}

fn stash_index(r: &mut Repository, oid: &str) -> Result<Option<usize>> {
    let mut idx = None;
    r.stash_foreach(|i, _, o| {
        if o.to_string() == oid {
            idx = Some(i);
        }
        true
    })?;
    Ok(idx)
}
fn paused(message: &str) -> AppError {
    AppError::new(
        "recovery",
        message,
        "Review recovery and continue only after your files are preserved.",
    )
}
fn validate_incoming(r: &Repository, oid: Oid) -> Result<()> {
    let tree = r.find_commit(oid)?.tree()?;
    let mut unsupported = false;
    tree.walk(git2::TreeWalkMode::PreOrder, |_, entry| {
        if entry.filemode() == 0o160000 || entry.name() == Some(".gitmodules") {
            unsupported = true;
        }
        if entry.name() == Some(".gitattributes") {
            if let Ok(blob) = r.find_blob(entry.id()) {
                if String::from_utf8_lossy(blob.content()).contains("filter=") {
                    unsupported = true;
                }
            }
        }
        git2::TreeWalkResult::Ok
    })?;
    if unsupported {
        return Err(AppError::new(
            "unsupportedRemote",
            "The incoming branch uses LFS/content filters or submodules.",
            "Use your Git client for this repository; recovery backups remain intact.",
        ));
    }
    Ok(())
}
