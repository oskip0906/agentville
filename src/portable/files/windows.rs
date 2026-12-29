//! Pin each ancestor without delete sharing while opening its children. Reject
//! reparse points (including junctions) on the opened handles.
use super::UNSAFE;
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x00200000;
const BACKUP_SEMANTICS: u32 = 0x02000000;
const SHARE_READ: u32 = 1;

pub(super) struct Dir {
    path: PathBuf,
    handles: Vec<File>,
}

impl Dir {
    pub fn open(path: &Path) -> Result<Self> {
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            anyhow::bail!(UNSAFE);
        };
        ensure!(
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
                && parts.next() == Some(Component::RootDir),
            UNSAFE
        );
        let mut dir = Self {
            path: prefix.as_os_str().into(),
            handles: Vec::new(),
        };
        dir.path.push(r"\");
        for part in parts {
            let Component::Normal(part) = part else {
                anyhow::bail!(UNSAFE)
            };
            let name = part.to_str().context(UNSAFE)?;
            ensure!(
                !name.contains([':', '/']) && !name.ends_with([' ', '.']),
                UNSAFE
            );
            dir.path.push(name);
            let file = OpenOptions::new()
                .read(true)
                .share_mode(SHARE_READ)
                .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
                .open(&dir.path)?;
            let meta = file.metadata()?;
            ensure!(
                meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0,
                UNSAFE
            );
            dir.handles.push(file);
        }
        Ok(dir)
    }

    pub fn child(&self, name: &str) -> Result<Self> {
        Self::open(&self.path.join(name))
    }

    pub fn same_as(&self, other: &Self) -> Result<bool> {
        // Both paths are pinned against rename and reparse.
        Ok(self.path == other.path)
    }

    pub fn source(&self, name: &str) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(self.path.join(name))?;
        ensure!(
            file.metadata()?.file_attributes() & REPARSE_POINT == 0,
            UNSAFE
        );
        Ok(file)
    }

    pub fn create(&self, name: &str) -> io::Result<File> {
        File::create_new(self.path.join(name))
    }

    pub fn mkdir(&self, name: &str) -> io::Result<()> {
        fs::create_dir(self.path.join(name))
    }

    pub fn remove(&self, name: &str, directory: bool) {
        let remove = if directory {
            fs::remove_dir
        } else {
            fs::remove_file
        };
        let _ = remove(self.path.join(name));
    }
}

// std::os::windows::fs::MetadataExt's link count and index are still unstable.
pub(super) fn identity(file: &File) -> Result<(u64, u64)> {
    #[repr(C)]
    #[derive(Default)]
    struct FileInformation {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(
            handle: std::os::windows::io::RawHandle,
            info: *mut FileInformation,
        ) -> i32;
    }
    let mut info = FileInformation::default();
    // SAFETY: the handle is live and info has the BY_HANDLE_FILE_INFORMATION layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(info.links == 1, UNSAFE);
    Ok((
        info.volume.into(),
        (u64::from(info.index_high) << 32) | u64::from(info.index_low),
    ))
}
