use crate::models::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Storage {
    pub root: PathBuf,
}
impl Storage {
    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }
    pub fn load_settings(&self) -> Result<Settings> {
        let p = self.root.join("config.json");
        if !p.exists() {
            return Ok(Settings::default());
        }
        let s: Settings = serde_json::from_slice(&fs::read(p)?)?;
        if s.version != 1 {
            return Err(AppError::new(
                "version",
                "Unsupported settings version.",
                "Use a compatible lazysync version.",
            ));
        }
        Ok(s)
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.write("config.json", s)
    }
    pub fn journal(&self) -> Result<Option<Recovery>> {
        let p = self.root.join("recovery.json");
        if !p.exists() {
            return Ok(None);
        }
        let r: Recovery = serde_json::from_slice(&fs::read(p)?)?;
        if r.version != 1 {
            return Err(AppError::new(
                "version",
                "Unsupported recovery version.",
                "Use a compatible lazysync version.",
            ));
        }
        Ok(if r.completed { None } else { Some(r) })
    }
    pub fn save_journal(&self, r: &Recovery) -> Result<()> {
        self.write("recovery.json", r)
    }
    pub fn write<T: serde::Serialize>(&self, name: &str, data: &T) -> Result<()> {
        atomic_write(&self.root.join(name), &serde_json::to_vec_pretty(data)?)
    }
    pub fn original_files(&self, r: &Recovery) -> Result<PathBuf> {
        let unsafe_path = || {
            AppError::new(
                "path",
                "Unexpected recovery folder.",
                "Review the recovery files.",
            )
        };
        if uuid::Uuid::parse_str(&r.operation_id)
            .map(|id| id.to_string())
            .as_deref()
            != Ok(r.operation_id.as_str())
        {
            return Err(unsafe_path());
        }
        let mut path = fs::canonicalize(&self.root)?;
        for part in ["recovery", &r.operation_id, "original-files"] {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Ok(meta) => {
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if meta.file_attributes() & 0x400 != 0 {
                            return Err(unsafe_path());
                        }
                    }
                    if !meta.is_dir() || fs::canonicalize(&path)? != path {
                        return Err(unsafe_path());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(path)
    }
    pub fn remove_verified_copies(&self, r: &Recovery) -> Result<()> {
        if !r.temporary_copies
            || !r.completed
            || r.phase != "cleanup"
            || r.in_flight
            || !r.conflicts.is_empty()
        {
            return Ok(());
        }
        let path = self.original_files(r)?;
        if !path.try_exists()? {
            return Ok(());
        }
        let checkout = fs::canonicalize(&r.folder)?;
        if path.starts_with(&checkout) || checkout.starts_with(&path) {
            return Err(AppError::new(
                "path",
                "Backup overlaps the checkout.",
                "Review the recovery folder.",
            ));
        }
        fs::remove_dir_all(&path)?;
        // Conflict copies live beside original-files. Only remove an empty parent.
        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir(parent);
        }
        Ok(())
    }
    pub fn conflict_folder(&self, r: &Recovery) -> Result<PathBuf> {
        let p = self.root.join("recovery").join(&r.operation_id);
        fs::create_dir_all(&p)?;
        Ok(p)
    }
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("path", "Invalid data path.", "Choose a valid folder."))?;
    fs::create_dir_all(parent)?;
    // tempfile passes both names directly to MoveFileExW, which needs verbatim long paths.
    #[cfg(windows)]
    let parent = fs::canonicalize(parent)?;
    #[cfg(windows)]
    let path = parent.join(
        path.file_name()
            .ok_or_else(|| AppError::new("path", "Missing filename.", "Choose a file."))?,
    );
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|_| {
        AppError::new(
            "storage",
            "Could not atomically save app data.",
            "Check permissions and disk space.",
        )
    })?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}
