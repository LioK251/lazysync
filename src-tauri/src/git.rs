use crate::{models::*, storage::atomic_write};
use git2::{FetchOptions, Oid, PushOptions, RemoteCallbacks, Repository, StatusOptions};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Component, Path},
    process::Command,
};

/// Call once at process startup, before Tauri starts threads or repository operations.
pub fn configure_network_timeouts() -> Result<()> {
    // libgit2's timeout options are process globals and must be initialized before threads exist.
    unsafe {
        git2::opts::set_server_connect_timeout_in_milliseconds(15000)?;
        git2::opts::set_server_timeout_in_milliseconds(30000)?;
    }
    Ok(())
}

pub fn validate_upload_files(r: &Repository) -> Result<()> {
    let paths = command(
        r.workdir().unwrap(),
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        None,
    )?;
    let mut large = vec![];
    for path in paths.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let name = String::from_utf8_lossy(path);
        if let Ok(metadata) = fs::symlink_metadata(r.workdir().unwrap().join(name.as_ref())) {
            if metadata.is_file()
                && metadata.len() > 100 * 1024 * 1024
                && !large.iter().any(|(path, _)| path == name.as_ref())
            {
                large.push((name.to_string(), metadata.len()));
            }
        }
    }
    if !large.is_empty() {
        return Err(AppError::new("largeFiles", format!("{} included file(s) exceed GitHub's 100 MiB limit: {}{}", large.len(), large.iter().take(5).map(|(path, size)| format!("{path} ({:.1} MiB)", *size as f64 / 1048576.0)).collect::<Vec<_>>().join(", "), if large.len() > 5 { ", …" } else { "" }), "Open Settings → Repository settings → ignored files and exclude those paths before syncing. Already tracked files must be untracked in a Git client. No files have been uploaded or removed."));
    }
    Ok(())
}

pub fn command(folder: &Path, args: &[&str], settings: Option<&Settings>) -> Result<Vec<u8>> {
    // An empty hooksPath can resolve to the checkout root. Use a real empty directory.
    let hooks = tempfile::tempdir()?;
    let disabled_hooks = format!("core.hooksPath={}", hooks.path().to_string_lossy());
    let mut c = Command::new("git");
    c.current_dir(folder)
        .args([
            "-c",
            &disabled_hooks,
            "-c",
            "commit.gpgSign=false",
            "-c",
            "rebase.autoStash=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        c.env_remove(key);
    }
    if let Some(s) = settings {
        c.env("GIT_AUTHOR_NAME", &s.commit_name)
            .env("GIT_COMMITTER_NAME", &s.commit_name)
            .env("GIT_AUTHOR_EMAIL", &s.commit_email)
            .env("GIT_COMMITTER_EMAIL", &s.commit_email);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let o = c.output().map_err(|_| {
        AppError::new(
            "gitMissing",
            "Git is not installed or is unavailable.",
            "Install Git and restart lazysync.",
        )
    })?;
    if !o.status.success() {
        return Err(AppError::new("gitCommand", "Git could not finish the operation.", "Review conflicts or open the repository in your Git client. Recovery backups are preserved."));
    }
    Ok(o.stdout)
}
pub fn open(folder: &str) -> Result<Repository> {
    let r = Repository::open_ext(folder, git2::RepositoryOpenFlags::NO_SEARCH, &[] as &[&str])?;
    if r.is_bare() || r.is_worktree() {
        return Err(AppError::new(
            "unsupported",
            "Bare repositories and linked worktrees are unsupported.",
            "Use a regular checkout.",
        ));
    }
    let root = r.workdir().ok_or_else(|| {
        AppError::new(
            "folder",
            "No checkout folder found.",
            "Choose a regular checkout.",
        )
    })?;
    if fs::canonicalize(root)? != fs::canonicalize(folder)? {
        return Err(AppError::new(
            "folder",
            "Choose the root of the checkout.",
            "Select the folder containing .git.",
        ));
    }
    Ok(r)
}
pub fn head(r: &Repository) -> Option<String> {
    r.head()
        .ok()
        .and_then(|h| h.target())
        .map(|o| o.to_string())
}
pub fn branch(r: &Repository) -> Result<String> {
    if r.head_detached().unwrap_or(false) {
        return Err(AppError::new(
            "branch",
            "The checkout has a detached HEAD.",
            "Check out a branch in your Git client.",
        ));
    }
    let h = r.find_reference("HEAD")?;
    Ok(h.symbolic_target()
        .and_then(|s| s.strip_prefix("refs/heads/"))
        .ok_or_else(|| {
            AppError::new(
                "branch",
                "Cannot determine current branch.",
                "Check out a branch.",
            )
        })?
        .to_string())
}
pub fn preflight(r: &Repository, mapping: &RepositoryMapping, allow_rebase: bool) -> Result<()> {
    if !allow_rebase && r.state() != git2::RepositoryState::Clean {
        return Err(AppError::new(
            "gitState",
            "Another Git operation is in progress.",
            "Finish it in your Git client first.",
        ));
    }
    if !allow_rebase && branch(r)? != mapping.branch {
        return Err(AppError::new(
            "branchChanged",
            "The active branch changed outside lazysync.",
            "Reconfirm this branch in Settings before syncing.",
        ));
    }
    let remote = r.find_remote("origin")?;
    #[cfg(not(test))]
    if remote.url() != Some(mapping.remote.url().as_str())
        || remote.pushurl().is_some_and(|u| u != mapping.remote.url())
    {
        return Err(AppError::new(
            "remoteChanged",
            "Origin no longer matches the selected GitHub repository.",
            "Reconnect the checkout after reviewing origin.",
        ));
    }
    #[cfg(test)]
    let _ = remote;
    let c = r.config()?;
    if c.get_bool("commit.gpgsign").unwrap_or(false) {
        return Err(AppError::new(
            "signing",
            "This repository requires signed commits.",
            "Use your Git client for this signing workflow.",
        ));
    }
    // Having Git LFS installed globally does not mean this checkout uses LFS.
    // Inspect effective attributes for each relevant path, including global/info attributes.
    let attrs = command(
        r.workdir().unwrap(),
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        None,
    )?;
    validate_repository_links(r, &attrs)?;
    let mut active_filter = false;
    for path in attrs.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let name = String::from_utf8_lossy(path);
        let attr = r.get_attr_bytes(
            Path::new(name.as_ref()),
            "filter",
            git2::AttrCheckFlags::FILE_THEN_INDEX,
        )?;
        if !matches!(
            git2::AttrValue::from_bytes(attr),
            git2::AttrValue::Unspecified | git2::AttrValue::False
        ) {
            active_filter = true;
            break;
        }
    }
    if active_filter {
        return Err(AppError::new(
            "filters",
            "This checkout uses a Git content filter, including LFS.",
            "Use your Git client for filtered files.",
        ));
    }
    for path in attrs
        .split(|b| *b == 0)
        .filter(|p| p.ends_with(b".gitattributes"))
    {
        if let Ok(text) = fs::read_to_string(
            r.workdir()
                .unwrap()
                .join(String::from_utf8_lossy(path).as_ref()),
        ) {
            if text.contains("filter=") {
                return Err(AppError::new(
                    "lfs",
                    "Git attribute filters, including LFS, are unsupported.",
                    "Use your Git client for this repository.",
                ));
            }
        }
    }
    let configured = c.get_string("core.hooksPath").ok().map(|p| {
        let p = Path::new(&p).to_path_buf();
        if p.is_absolute() {
            p
        } else {
            r.workdir().unwrap().join(p)
        }
    });
    let hooks = configured.unwrap_or_else(|| r.path().join("hooks"));
    if hooks.exists() {
        for entry in fs::read_dir(hooks)? {
            let e = entry?;
            if e.file_type()?.is_file() && !e.file_name().to_string_lossy().ends_with(".sample") {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if e.metadata()?.permissions().mode() & 0o111 == 0 {
                        continue;
                    }
                }
                return Err(AppError::new(
                    "hooks",
                    "Active Git hooks are unsupported.",
                    "Use your Git client to run this repository's hooks.",
                ));
            }
        }
    }
    if r.is_shallow() {
        return Err(AppError::new(
            "shallow",
            "Shallow clones are unsupported.",
            "Fetch full history with your Git client.",
        ));
    }
    let upstream_remote = c
        .get_string(&format!("branch.{}.remote", mapping.branch))
        .ok();
    let upstream_merge = c
        .get_string(&format!("branch.{}.merge", mapping.branch))
        .ok();
    if upstream_remote.as_deref().is_some_and(|v| v != "origin")
        || upstream_merge
            .as_deref()
            .is_some_and(|v| v != format!("refs/heads/{}", mapping.branch))
    {
        return Err(AppError::new(
            "upstream",
            "Branch upstream differs from the selected branch on origin.",
            "Review and reconnect the branch.",
        ));
    }
    Ok(())
}

fn validate_repository_links(r: &Repository, paths: &[u8]) -> Result<()> {
    let root = r.workdir().unwrap();
    let mut links = std::collections::BTreeSet::new();
    for entry in r.index()?.iter().filter(|e| e.mode == 0o160000) {
        links.insert(String::from_utf8_lossy(&entry.path).into_owned());
    }
    for submodule in r.submodules()? {
        links.insert(submodule.path().to_string_lossy().into_owned());
    }
    if !links.is_empty() || root.join(".gitmodules").exists() {
        return Err(AppError::new(
            "submodules",
            format!("Submodules or staged repository links are unsupported: {}.",
                if links.is_empty() { ".gitmodules".into() } else { links.into_iter().collect::<Vec<_>>().join(", ") }),
            "Sync these projects separately. To exclude a staged repository link, first remove only that link from the parent Git index, then ignore its folder. Keep its files and .git history intact; do not delete .git folders.",
        ));
    }
    // Git add -A turns an untracked embedded repository into a gitlink. Detect it before any
    // backup, stash, or staging step, checking only included paths and caching ancestor visits.
    let mut checked = std::collections::HashSet::new();
    let mut nested = std::collections::BTreeSet::new();
    for path in paths.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let name = String::from_utf8_lossy(path);
        let relative = Path::new(name.as_ref());
        let mut directory = Some(relative);
        while let Some(dir) = directory.filter(|p| !p.as_os_str().is_empty()) {
            if !checked.insert(dir.to_path_buf()) {
                break;
            }
            if root.join(dir).join(".git").exists() {
                nested.insert(dir.to_string_lossy().replace('\\', "/"));
            }
            directory = dir.parent();
        }
    }
    if !nested.is_empty() {
        return Err(AppError::new(
            "nestedRepositories",
            format!("These included folders have their own Git repositories: {}.", nested.into_iter().collect::<Vec<_>>().join(", ")),
            "Ignore those folders in Repository settings and sync them separately, or use a Git client for a submodule workflow. No files have been staged or uploaded by this sync. Keep their .git folders intact.",
        ));
    }
    Ok(())
}
pub fn callbacks(token: &str) -> RemoteCallbacks<'_> {
    let mut cb = RemoteCallbacks::new();
    cb.credentials(move |url, _, _| {
        if url.starts_with("https://github.com/") {
            git2::Cred::userpass_plaintext("x-access-token", token)
        } else {
            Err(git2::Error::from_str(
                "Only GitHub HTTPS credentials are supported",
            ))
        }
    });
    cb
}
pub fn fetch(r: &Repository, b: &str, token: &str) -> Result<()> {
    fetch_with_progress(r, b, token, |_| {})
}
pub fn fetch_with_progress(
    r: &Repository,
    b: &str,
    token: &str,
    mut emit: impl FnMut(&str),
) -> Result<()> {
    let mut o = FetchOptions::new();
    let mut cb = callbacks(token);
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    cb.transfer_progress(move |p| {
        if last.elapsed() >= std::time::Duration::from_millis(250)
            || p.received_objects() == p.total_objects()
        {
            let percent = p.received_objects() * 100 / p.total_objects().max(1);
            emit(&format!("fetch:Receiving cloud changes · {percent}%"));
            last = std::time::Instant::now();
        }
        true
    });
    o.remote_callbacks(cb);
    o.prune(git2::FetchPrune::On);
    // Fetch all branches to distinguish an empty/missing target from a network failure.
    r.find_remote("origin")?
        .fetch(&["+refs/heads/*:refs/remotes/origin/*"], Some(&mut o), None)?;
    let mut c = r.config()?;
    c.set_str(&format!("branch.{b}.remote"), "origin")?;
    c.set_str(&format!("branch.{b}.merge"), &format!("refs/heads/{b}"))?;
    Ok(())
}
pub fn push(r: &Repository, b: &str, token: &str) -> Result<()> {
    push_with_progress(r, b, token, |_| {})
}
pub fn push_with_progress(
    r: &Repository,
    b: &str,
    token: &str,
    emit: impl FnMut(&str),
) -> Result<()> {
    let mut rejection = None;
    let progress = std::cell::RefCell::new(emit);
    let last = std::cell::Cell::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
    let mut cb = callbacks(token);
    cb.pack_progress(|_, current, total| {
        if last.get().elapsed() >= std::time::Duration::from_millis(250) || current == total {
            (progress.borrow_mut())(&format!(
                "push:Preparing upload · {}%",
                current * 100 / total.max(1)
            ));
            last.set(std::time::Instant::now());
        }
    });
    cb.push_transfer_progress(|current, total, bytes| {
        if last.get().elapsed() >= std::time::Duration::from_millis(250) || current == total {
            (progress.borrow_mut())(&format!(
                "push:Uploading · {}% · {:.1} MiB",
                current * 100 / total.max(1),
                bytes as f64 / 1048576.0
            ));
            last.set(std::time::Instant::now());
        }
    });
    cb.push_update_reference(|_, msg| {
        if let Some(m) = msg {
            rejection = Some(m.to_owned());
        }
        Ok(())
    });
    let mut opts = PushOptions::new();
    opts.remote_callbacks(cb);
    let result = r.find_remote("origin")?.push(
        &[&format!("refs/heads/{b}:refs/heads/{b}")],
        Some(&mut opts),
    );
    drop(opts);
    if rejection.is_some()
        || result
            .as_ref()
            .is_err_and(|e| e.code() == git2::ErrorCode::NotFastForward)
    {
        return Err(AppError::new(
            "pushRejected",
            "The remote rejected the push.",
            "Refetch and retry; never force push.",
        ));
    }
    result?;
    Ok(())
}
/// Porcelain without rename pairing gives one NUL-terminated record per path,
/// even for an unborn HEAD. Do not refresh the index under the recovery fingerprint.
pub fn pending_files(root: &Path) -> Result<Vec<String>> {
    let output = command(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ],
        None,
    )?;
    let mut paths = Vec::new();
    for entry in output.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let [index, worktree, b' ', path @ ..] = entry else {
            return Err(AppError::new(
                "status",
                "Unexpected Git status output.",
                "Review the checkout in Git.",
            ));
        };
        if *worktree == b'D' || (*index == b'D' && *worktree == b' ') {
            continue;
        }
        let name = std::str::from_utf8(path).map_err(|_| {
            AppError::new(
                "path",
                "A backup filename is not valid UTF-8.",
                "Review this checkout in Git.",
            )
        })?;
        paths.push(name.to_owned());
    }
    Ok(paths)
}
pub fn counts(r: &Repository) -> Result<DiffCounts> {
    let mut opt = StatusOptions::new();
    opt.include_untracked(true).recurse_untracked_dirs(true);
    let mut c = DiffCounts::default();
    for s in r.statuses(Some(&mut opt))?.iter() {
        let x = s.status();
        if x.intersects(git2::Status::WT_DELETED | git2::Status::INDEX_DELETED) {
            c.deleted += 1;
        } else if x.intersects(git2::Status::WT_NEW | git2::Status::INDEX_NEW) {
            c.added += 1;
        } else if x != git2::Status::CURRENT {
            c.modified += 1;
        }
    }
    Ok(c)
}
pub fn dirty(r: &Repository) -> Result<bool> {
    let c = counts(r)?;
    Ok(c.added + c.modified + c.deleted > 0)
}
pub fn ahead_behind(r: &Repository, b: &str) -> Result<(u32, u32)> {
    match (
        r.head().ok().and_then(|h| h.target()),
        r.refname_to_id(&format!("refs/remotes/origin/{b}")).ok(),
    ) {
        (Some(h), Some(u)) => {
            let (a, b) = r.graph_ahead_behind(h, u)?;
            Ok((a as u32, b as u32))
        }
        (Some(_), None) => Ok((1, 0)),
        (None, Some(_)) => Ok((0, 1)),
        _ => Ok((0, 0)),
    }
}
pub fn fingerprint(r: &Repository) -> Result<String> {
    fingerprint_parts(r, true, None)
}
/// Watcher observations use metadata; full content hashes are reserved for recovery boundaries.
pub fn observation_fingerprint(r: &Repository) -> Result<String> {
    let mut digest = Sha256::new();
    digest.update(head(r).unwrap_or_default());
    digest.update(branch(r).unwrap_or_else(|_| "detached".into()));
    let paths = command(
        r.workdir().unwrap(),
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        None,
    )?;
    let mut paths: Vec<_> = paths.split(|b| *b == 0).filter(|p| !p.is_empty()).collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        digest.update(path);
        let path = r
            .workdir()
            .unwrap()
            .join(String::from_utf8_lossy(path).as_ref());
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                digest.update(metadata.len().to_le_bytes());
                digest.update([
                    metadata.is_dir() as u8,
                    metadata.file_type().is_symlink() as u8,
                ]);
                if let Ok(time) = metadata.modified().and_then(|t| {
                    t.duration_since(std::time::UNIX_EPOCH)
                        .map_err(std::io::Error::other)
                }) {
                    digest.update(time.as_nanos().to_le_bytes());
                }
                if metadata.file_type().is_symlink() {
                    digest.update(fs::read_link(path)?.to_string_lossy().as_bytes());
                }
            }
            Err(_) => digest.update(b"missing"),
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}
pub fn worktree_fingerprint(r: &Repository) -> Result<String> {
    fingerprint_parts(r, false, None)
}
pub fn fingerprint_except(r: &Repository, except: &str) -> Result<String> {
    fingerprint_parts(r, true, Some(except))
}
fn fingerprint_parts(r: &Repository, include_git: bool, except: Option<&str>) -> Result<String> {
    let mut digest = Sha256::new();
    if include_git {
        digest.update(head(r).unwrap_or_default());
        digest.update(branch(r).unwrap_or_else(|_| "detached".into()));
        if let Ok(b) = fs::read(r.path().join("index")) {
            digest.update(b);
        }
    }
    let paths = command(
        r.workdir().unwrap(),
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        None,
    )?;
    let mut paths: Vec<_> = paths.split(|b| *b == 0).filter(|p| !p.is_empty()).collect();
    paths.sort();
    paths.dedup();
    for p in paths {
        if except.is_some_and(|name| name.as_bytes() == p) {
            continue;
        }
        let path = r
            .workdir()
            .unwrap()
            .join(String::from_utf8_lossy(p).as_ref());
        if !include_git && fs::symlink_metadata(&path).is_err() {
            continue;
        }
        digest.update(p);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
                digest.update(fs::read_link(path)?.to_string_lossy().as_bytes())
            }
            Ok(m) if m.is_file() => {
                use std::io::Read;
                let mut f = fs::File::open(path)?;
                let mut buf = [0u8; 65536];
                loop {
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    digest.update(&buf[..n]);
                }
            }
            _ => digest.update(b"missing"),
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}
pub fn safe_path(root: &Path, name: &str) -> Result<std::path::PathBuf> {
    let p = Path::new(name);
    if p.components().any(|c| !matches!(c, Component::Normal(_)))
        || name.is_empty()
        || name.contains('\\')
        || name.contains(':')
        || p.components()
            .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".git"))
    {
        return Err(AppError::new(
            "path",
            "Unsafe repository path.",
            "Resolve this file with your Git client.",
        ));
    }
    let mut current = root.to_path_buf();
    for c in p.components() {
        current.push(c);
        if fs::symlink_metadata(&current).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(AppError::new(
                "symlink",
                "Resolution through a symbolic link is unsupported.",
                "Resolve with your Git client.",
            ));
        }
    }
    Ok(root.join(p))
}
pub fn attach(
    remote: &RemoteRepository,
    folder: &str,
    initialize: bool,
) -> Result<RepositoryMapping> {
    fs::create_dir_all(folder)?;
    let r = match open(folder) {
        Ok(r) => r,
        Err(e) => {
            if !initialize
                || Path::new(folder).join(".git").exists()
                || Repository::discover(folder).is_ok()
            {
                return Err(e);
            }
            let mut opts = git2::RepositoryInitOptions::new();
            opts.initial_head("main");
            Repository::init_opts(folder, &opts)?
        }
    };
    match r.find_remote("origin") {
        Ok(o) => {
            if o.url() != Some(remote.url().as_str())
                || o.pushurl().is_some_and(|u| u != remote.url())
            {
                return Err(AppError::new(
                    "remoteConflict",
                    "Existing origin points to another repository.",
                    "Review origin in your Git client; lazysync will not replace it.",
                ));
            }
        }
        Err(_) if initialize => {
            r.remote("origin", &remote.url())?;
        }
        Err(e) => return Err(e.into()),
    }
    let b = branch(&r)?;
    let m = RepositoryMapping {
        remote: remote.clone(),
        folder: fs::canonicalize(folder)?.to_string_lossy().into_owned(),
        branch: b,
        last_sync: None,
    };
    preflight(&r, &m, false)?;
    Ok(m)
}
pub fn clone_repo(
    remote: &RemoteRepository,
    folder: &str,
    token: &str,
) -> Result<RepositoryMapping> {
    let p = Path::new(folder);
    if p.exists() && fs::read_dir(p)?.next().is_some() {
        return Err(AppError::new(
            "notEmpty",
            "Clone destination must be empty.",
            "Choose an empty folder.",
        ));
    }
    let mut opts = FetchOptions::new();
    opts.remote_callbacks(callbacks(token));
    let mut builder = git2::build::RepoBuilder::new();
    builder.fetch_options(opts);
    builder.clone(&remote.url(), p)?;
    attach(remote, folder, false)
}
pub fn history(r: &Repository, page: u32) -> Result<Vec<Commit>> {
    if head(r).is_none() {
        return Ok(vec![]);
    }
    let mut w = r.revwalk()?;
    w.push_head()?;
    w.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    w.skip(page.min(10000) as usize * 20)
        .take(20)
        .map(|o| {
            let c = r.find_commit(o?)?;
            let author = c.author().name().unwrap_or("Unknown").to_string();
            Ok(Commit {
                oid: c.id().to_string(),
                summary: c.summary().unwrap_or("Untitled commit").into(),
                author,
                timestamp: chrono::DateTime::from_timestamp(c.time().seconds(), 0)
                    .unwrap_or_default()
                    .to_rfc3339(),
            })
        })
        .collect()
}
pub fn diffs(r: &Repository, oid: Option<&str>) -> Result<Vec<FileDiff>> {
    let mut opts = git2::DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .max_size(1024 * 1024);
    let diff = if let Some(oid) = oid {
        let c = r.find_commit(Oid::from_str(oid)?)?;
        let t = c.tree()?;
        let p = c.parent(0).ok().and_then(|c| c.tree().ok());
        r.diff_tree_to_tree(p.as_ref(), Some(&t), Some(&mut opts))?
    } else {
        let t = r.head().ok().and_then(|h| h.peel_to_tree().ok());
        r.diff_tree_to_workdir_with_index(t.as_ref(), Some(&mut opts))?
    };
    let mut result = vec![];
    for i in 0..diff.deltas().len().min(200) {
        let delta = diff.get_delta(i).unwrap();
        let mut patch = String::new();
        let mut binary = delta.flags().contains(git2::DiffFlags::BINARY);
        let mut truncated = false;
        if let Some(mut p) = git2::Patch::from_diff(&diff, i)? {
            let buf = p.to_buf()?;
            let b: &[u8] = &buf;
            binary |= b.contains(&0) || std::str::from_utf8(b).is_err();
            truncated = b.len() > 65536;
            if !binary {
                patch = String::from_utf8_lossy(&b[..b.len().min(65536)]).into_owned();
            }
        }
        binary |= delta.old_file().is_binary() || delta.new_file().is_binary();
        if patch.lines().any(|line| line.starts_with("Binary files ")) {
            binary = true;
        }
        if let Some(path) = delta.new_file().path().filter(|_| oid.is_none()) {
            if let Ok(local) = safe_path(r.workdir().unwrap(), &path.to_string_lossy()) {
                if let Ok(mut file) = fs::File::open(local) {
                    use std::io::Read;
                    let mut buf = [0u8; 8192];
                    if let Ok(n) = file.read(&mut buf) {
                        binary |= buf[..n].contains(&0);
                    }
                }
            }
        }
        result.push(FileDiff {
            path: delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .unwrap_or(Path::new("unknown"))
                .to_string_lossy()
                .into_owned(),
            binary,
            truncated,
            patch,
        });
    }
    Ok(result)
}
pub fn write_resolution(r: &Repository, name: &str, bytes: Option<&[u8]>) -> Result<()> {
    let p = safe_path(r.workdir().unwrap(), name)?;
    if let Some(bytes) = bytes {
        atomic_write(&p, bytes)?;
        command(r.workdir().unwrap(), &["add", "--", name], None)?;
    } else {
        if p.is_file() {
            fs::remove_file(p)?;
        }
        command(r.workdir().unwrap(), &["add", "-A", "--", name], None)?;
    }
    Ok(())
}

pub fn comparison_files(r: &Repository, branch: &str) -> Result<ComparisonList> {
    let cloud_oid = match r.refname_to_id(&format!("refs/remotes/origin/{branch}")) {
        Ok(oid) => Some(oid),
        Err(e) if e.code() == git2::ErrorCode::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let tree = cloud_oid
        .map(|oid| r.find_commit(oid)?.tree())
        .transpose()?;
    let mut opts = git2::DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_typechange(true);
    let diff = r.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut opts))?;
    let odb = r.odb()?;
    let files: Vec<_> = diff
        .deltas()
        .filter_map(|delta| {
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())?;
            Some(ComparisonFile {
                path: path.to_string_lossy().into_owned(),
                status: match delta.status() {
                    git2::Delta::Added | git2::Delta::Untracked => "localOnly",
                    git2::Delta::Deleted => "cloudOnly",
                    _ => "modified",
                }
                .into(),
                local_size: safe_path(r.workdir()?, &path.to_string_lossy())
                    .ok()
                    .and_then(|p| fs::metadata(p).ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len()),
                cloud_size: tree
                    .as_ref()
                    .and_then(|t| t.get_path(path).ok())
                    .and_then(|e| odb.read_header(e.id()).ok())
                    .filter(|(_, kind)| *kind == git2::ObjectType::Blob)
                    .map(|(size, _)| size as u64),
            })
        })
        .collect();
    Ok(ComparisonList {
        snapshot: uuid::Uuid::new_v4().to_string(),
        total: files.len(),
        files,
        cloud_oid: cloud_oid.map(|oid| oid.to_string()),
        branch: branch.into(),
        checked_at: chrono::Utc::now().to_rfc3339(),
    })
}
pub fn file_comparison(
    r: &Repository,
    path: &str,
    cloud_oid: Option<&str>,
) -> Result<FileComparison> {
    use std::io::Read;
    let local_path = safe_path(
        r.workdir().ok_or_else(|| {
            AppError::new(
                "bare",
                "A working folder is required.",
                "Connect a checkout.",
            )
        })?,
        path,
    )?;
    let (local_bytes, local_size) = match fs::File::open(local_path) {
        Ok(file) => {
            let size = file.metadata()?.len();
            let mut bytes = vec![];
            file.take(65537).read_to_end(&mut bytes)?;
            (Some(bytes), Some(size))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, None),
        Err(e) => return Err(e.into()),
    };
    let (cloud_bytes, cloud_size) = if let Some(oid) = cloud_oid {
        let tree = r.find_commit(Oid::from_str(oid)?)?.tree()?;
        match tree.get_path(Path::new(path)) {
            Ok(entry) => {
                if entry.kind() != Some(git2::ObjectType::Blob) || entry.filemode() == 0o120000 {
                    return Err(AppError::new(
                        "comparisonType",
                        "This path is a submodule or symbolic link.",
                        "Compare it in your Git client.",
                    ));
                }
                let blob = r.find_blob(entry.id())?;
                (
                    Some(blob.content()[..blob.size().min(65537)].to_vec()),
                    Some(blob.size() as u64),
                )
            }
            Err(e) if e.code() == git2::ErrorCode::NotFound => (None, None),
            Err(e) => return Err(e.into()),
        }
    } else {
        (None, None)
    };
    // Truncated UTF-8 previews can end inside a codepoint; do not label that binary.
    let binary = [&local_bytes, &cloud_bytes]
        .into_iter()
        .flatten()
        .any(|b| b.contains(&0) || std::str::from_utf8(b).is_err_and(|e| e.error_len().is_some()));
    let truncated = [&local_bytes, &cloud_bytes]
        .into_iter()
        .flatten()
        .any(|b| b.len() > 65536);
    let text = |bytes: Option<Vec<u8>>| {
        bytes.map(|b| {
            if binary {
                String::new()
            } else {
                String::from_utf8_lossy(&b[..b.len().min(65536)]).into_owned()
            }
        })
    };
    Ok(FileComparison {
        path: path.into(),
        local: text(local_bytes),
        cloud: text(cloud_bytes),
        local_size,
        cloud_size,
        binary,
        truncated,
    })
}
