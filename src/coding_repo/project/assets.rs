//! Only object references survive a snapshot. Read bodies from the local object
//! store into bounded buffers, never from the checkout or a Git filter.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{BufReader, Read};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Blob {
    pub id: String,
    pub size: usize,
    pub executable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Assets {
    root: String,
    blobs: BTreeMap<String, Blob>,
    executable: BTreeSet<String>,
    digests: BTreeMap<String, [u8; 32]>,
}

fn batch(
    git: &Git,
    blobs: &BTreeMap<String, Blob>,
    mut consume: impl FnMut(&str, &Blob, &mut dyn Read) -> Result<()> + Send,
) -> Result<()> {
    let mut requests = Vec::new();
    for blob in blobs.values() {
        writeln!(requests, "{}", blob.id)?;
    }
    git.read_output(&["cat-file", "--batch"], &requests, |stdout| {
        let mut reader = BufReader::new(stdout);
        let mut header = [0; 80];
        for (path, blob) in blobs {
            let expected = format!("{} blob {}\n", blob.id, blob.size);
            let actual = &mut header[..expected.len()];
            reader.read_exact(actual)?;
            ensure!(actual == expected.as_bytes(), UNSAFE);
            let mut body = reader.by_ref().take(blob.size as u64);
            consume(path, blob, &mut body)?;
            ensure!(body.limit() == 0, UNSAFE);
            reader.read_exact(&mut header[..1])?;
            ensure!(header[0] == b'\n', UNSAFE);
        }
        ensure!(reader.read(&mut header)? == 0, UNSAFE);
        Ok(())
    })
}

impl Assets {
    pub(super) fn classify(git: &Git, blobs: &BTreeMap<String, Blob>) -> Result<(Map, Self)> {
        let mut text = Map::new();
        let mut bytes = 0;
        let mut assets = Self {
            root: git
                .dir
                .parent()
                .and_then(Path::to_str)
                .context(UNSAFE)?
                .into(),
            ..Self::default()
        };
        // Overlap windows so a credential crossing a chunk boundary is screened.
        const OVERLAP: usize = 512;
        let mut buf = vec![0; MAX_FILE + OVERLAP];
        batch(git, blobs, |path, blob, body| {
            if blob.executable {
                assets.executable.insert(path.into());
            }
            let mut digest = Sha256::new();
            let mut remaining = blob.size;
            let mut keep = 0;
            loop {
                let n = remaining.min(MAX_FILE);
                body.read_exact(&mut buf[keep..keep + n])?;
                let part = &buf[..keep + n];
                if blob.size <= MAX_FILE
                    && !part.contains(&0)
                    && let Ok(value) = std::str::from_utf8(part)
                {
                    bytes += value.len();
                    check_size(text.len() + 1, bytes)?;
                    text.insert(path.into(), value.into());
                    return Ok(());
                }
                ensure!(
                    !policy::asset_secret(part),
                    "Possible credential in {path}. Remove secrets before review."
                );
                digest.update(&buf[keep..keep + n]);
                remaining -= n;
                if remaining == 0 {
                    break;
                }
                let end = keep + n;
                keep = OVERLAP;
                buf.copy_within(end - keep..end, 0);
            }
            assets.blobs.insert(path.into(), blob.clone());
            assets.digests.insert(path.into(), digest.finalize().into());
            Ok(())
        })?;
        assets.validate(&text)?;
        Ok((text, assets))
    }

    pub fn paths(&self) -> impl Iterator<Item = &String> {
        self.blobs.keys()
    }

    pub fn size(&self, path: &str) -> Option<usize> {
        self.blobs.get(path).map(|b| b.size)
    }

    pub fn len(&self) -> usize {
        self.blobs.len()
    }

    pub fn check_locks(&self, locks: &str) -> Result<()> {
        for path in locks.lines().filter_map(|l| l.strip_prefix('!')) {
            ensure!(
                !self.blobs.contains_key(path),
                "Cannot unlock opaque file: {path}."
            );
        }
        Ok(())
    }

    pub fn validate(&self, text: &Map) -> Result<()> {
        check_tree(
            self.len() + text.len(),
            self.blobs.values().map(|b| b.size).sum::<usize>()
                + text.values().map(String::len).sum::<usize>(),
        )?;
        policy::paths(text, self)
    }

    // Binary-safe stream for the fixed container importer. No tar paths,
    // symlinks, host metadata or Git configuration cross this boundary.
    pub fn write_snapshot(
        &self,
        text: &Map,
        out: &mut (impl Write + Send),
        check: impl Fn() -> Result<()> + Sync,
    ) -> Result<()> {
        self.validate(text)?;
        validate(text)?;
        let header = |out: &mut dyn Write, path: &str, size: usize| -> Result<()> {
            check()?;
            writeln!(
                out,
                "{}",
                serde_json::json!([path, size, self.executable.contains(path)])
            )?;
            Ok(())
        };
        for (path, body) in text {
            header(out, path, body.len())?;
            out.write_all(body.as_bytes())?;
        }
        if !self.blobs.is_empty() {
            check()?;
            let git = Git::open_repo(&self.root, None)?;
            let mut buf = vec![0; 65536];
            batch(&git, &self.blobs, |path, blob, body| {
                header(out, path, blob.size)?;
                let mut digest = Sha256::new();
                loop {
                    check()?;
                    let n = body.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    digest.update(&buf[..n]);
                    out.write_all(&buf[..n])?;
                }
                ensure!(
                    self.digests[path] == <[u8; 32]>::from(digest.finalize()),
                    "Opaque file changed. Save and review again."
                );
                Ok(())
            })?;
        }
        out.write_all(b"[]\n")?;
        Ok(())
    }

    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn stage(&self, work: &Path, check: impl Fn() -> Result<()> + Sync) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        if self.blobs.is_empty() {
            return Ok(());
        }
        check()?;
        let git = Git::open_repo(&self.root, None)?;
        let mut buf = vec![0; 65536];
        batch(&git, &self.blobs, |path, blob, body| {
            check()?;
            let dest = work.join(path);
            fs::create_dir_all(dest.parent().context(UNSAFE)?)?;
            let mut file = fs::File::create_new(dest)?;
            loop {
                check()?;
                let n = body.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n])?;
            }
            if blob.executable {
                file.set_permissions(fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        })
    }
}
