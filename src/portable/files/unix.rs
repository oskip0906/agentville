//! Resolve one component at a time relative to pinned directory descriptors.
//! O_NOFOLLOW on the final path alone would still follow ancestor symlinks.
use super::UNSAFE;
use anyhow::{Result, ensure};
use std::{
    ffi::CString,
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::MetadataExt,
    },
    path::{Component, Path},
};

pub(super) struct Dir(File);

impl Dir {
    pub fn open(path: &Path) -> Result<Self> {
        let mut dir = Self(File::open("/")?);
        for component in path.components() {
            if let Component::Normal(part) = component {
                dir = dir.child(part.to_str().ok_or_else(|| anyhow::anyhow!(UNSAFE))?)?;
            }
        }
        Ok(dir)
    }

    fn file(&self, name: &str, flags: i32) -> io::Result<File> {
        let name = CString::new(name)?;
        let flags = flags | libc::O_CLOEXEC | libc::O_NOFOLLOW;
        // SAFETY: the directory and NUL-terminated name outlive the call. The
        // mode argument applies only when O_CREAT is set.
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                flags,
                0o600 as libc::c_int,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a new, owned descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub fn child(&self, name: &str) -> io::Result<Self> {
        self.file(name, libc::O_RDONLY | libc::O_DIRECTORY)
            .map(Self)
    }

    pub fn same_as(&self, other: &Self) -> io::Result<bool> {
        let a = self.0.metadata()?;
        let b = other.0.metadata()?;
        Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
    }

    pub fn source(&self, name: &str) -> io::Result<File> {
        self.file(name, libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOCTTY)
    }

    pub fn create(&self, name: &str) -> io::Result<File> {
        self.file(name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)
    }

    pub fn mkdir(&self, name: &str) -> io::Result<()> {
        let name = CString::new(name)?;
        // SAFETY: both the descriptor and name remain valid for the call.
        if unsafe { libc::mkdirat(self.0.as_raw_fd(), name.as_ptr(), 0o700) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn remove(&self, name: &str, directory: bool) {
        let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
        let name = CString::new(name).expect("validated name");
        // SAFETY: valid descriptor and name. Only remove our own entries on failure.
        unsafe { libc::unlinkat(self.0.as_raw_fd(), name.as_ptr(), flags) };
    }
}

pub(super) fn identity(file: &File) -> Result<(u64, u64)> {
    let meta = file.metadata()?;
    ensure!(meta.nlink() == 1, UNSAFE);
    Ok((meta.dev(), meta.ino()))
}
