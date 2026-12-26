//! Take a bounded snapshot instead of exposing live dependency trees. Never
//! follow a link on the host, including in a source's parent directories.
use super::*;
use std::{
    ffi::CString,
    os::{
        fd::FromRawFd,
        unix::fs::{MetadataExt, PermissionsExt, symlink},
    },
    path::PathBuf,
    sync::LazyLock,
};

const BAD: &str = "Dependency missing, unsafe or too large. Map a dedicated installed directory without credentials, hidden files or escaping links.";
pub(super) const REGISTRY: &str = "index.crates.io-1949cf8c6b5b557f";

#[derive(Default)]
pub(super) struct Mounts {
    pub(super) rust: Option<PathBuf>,
    binds: Vec<(PathBuf, String)>,
    bins: Vec<String>,
}

impl Mounts {
    pub(super) fn attach(&self, cmd: &mut Command) -> String {
        for (src, dest) in &self.binds {
            cmd.arg("--ro-bind").arg(src).arg(dest);
        }
        let mut bins = self.bins.clone();
        bins.push("/rust/bin:/usr/bin:/bin".to_owned());
        bins.join(":")
    }
}

fn safe(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.starts_with('.')
        && !name.contains(':')
        && relative(name)
        && ![
            "credential",
            "secret",
            "password",
            "private_key",
            "api_key",
            "id_rsa",
            "id_ed25519",
        ]
        .iter()
        .any(|s| lower.contains(s))
        && !matches!(
            lower.split('.').next(),
            Some("token" | "tokens" | "passwd" | "shadow" | "netrc" | "key" | "keys" | "authinfo")
        )
        && ![".key", ".pem", ".pfx", ".p12", ".kdbx", ".jks", ".env"]
            .iter()
            .any(|s| lower.ends_with(s))
}

// Pin the inode before inspecting its type or contents. O_PATH also avoids
// opening devices and hanging on FIFOs. The private snapshot is the only
// host directory Bubblewrap will use for dependency mounts.
pub(super) fn pin(path: &Path) -> Result<File> {
    let name = CString::new(path.as_os_str().as_encoded_bytes())?;
    // SAFETY: zero initializes all open_how fields. The kernel borrows both
    // pointers for this call and returns a new owned descriptor on success.
    unsafe {
        let mut how: libc::open_how = std::mem::zeroed();
        how.flags = (libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u64;
        how.resolve = libc::RESOLVE_NO_SYMLINKS;
        let fd = libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            name.as_ptr(),
            &how,
            size_of_val(&how),
        );
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(File::from_raw_fd(fd as i32))
    }
}

#[derive(Default)]
struct Snapshot {
    count: usize,
    bytes: u64,
}

impl Snapshot {
    fn copy(
        &mut self,
        src: &Path,
        dest: &Path,
        depth: usize,
        cargo: bool,
        budget: &Budget,
    ) -> Result<()> {
        budget.check()?;
        self.count += 1;
        ensure!(depth <= 48 && self.count <= 60000, BAD);
        let file = pin(src)?;
        let meta = file.metadata()?;
        let pinned = format!("/proc/self/fd/{}", file.as_raw_fd());
        if meta.is_dir() {
            fs::create_dir(dest)?;
            for entry in fs::read_dir(pinned)? {
                let name = entry?.file_name().into_string().map_err(|_| anyhow!(BAD))?;
                if cargo && depth == 0 {
                    let index = src.parent().is_some_and(|p| p.ends_with("index"));
                    if index && name == "config.json" {
                        // Never take registry routing or authentication settings from the host.
                        continue;
                    }
                    ensure!(
                        if index {
                            name == ".cache"
                        } else {
                            name.ends_with(".crate")
                        },
                        BAD
                    );
                }
                if name == "__pycache__"
                    || name.ends_with(".pyc")
                    || name == "direct_url.json"
                    || (depth == 0
                        && src.ends_with("site-packages")
                        && (name == "pip"
                            || name.starts_with("pip-") && name.ends_with(".dist-info")))
                {
                    continue;
                }
                ensure!(
                    safe(&name)
                        || matches!(name.as_str(), ".bin" | ".package-lock.json")
                        || (cargo && depth == 0 && name == ".cache"),
                    BAD
                );
                self.copy(
                    &src.join(&name),
                    &dest.join(&name),
                    depth + 1,
                    cargo,
                    budget,
                )?;
            }
        } else if meta.is_symlink() && !cargo && depth > 0 {
            // Permit npm's .bin links. Only a leading run of '..' is
            // allowed, bounded by the link's depth inside this snapshot.
            let target = fs::read_link(src)?;
            let mut tail = target.to_str().context(BAD)?;
            let mut up = 0;
            while let Some(rest) = tail.strip_prefix("../") {
                up += 1;
                tail = rest;
            }
            ensure!(
                up < depth && relative(tail) && tail.split('/').all(safe),
                BAD
            );
            symlink(target, dest)?;
        } else {
            ensure!(
                meta.is_file() && meta.nlink() == 1 && meta.len() <= 256 << 20,
                BAD
            );
            self.bytes += meta.len();
            ensure!(self.bytes <= 1024 << 20, BAD);
            let mut input = File::open(pinned)?.take(meta.len() + 1);
            let mut output = File::create(dest)?;
            // Also check binary contents, including matches spanning chunks.
            static SECRET: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
                regex::bytes::Regex::new(
                    r#"(?ix-u)
                    -----BEGIN\x20[A-Z0-9\x20]{0,40}PRIVATE\x20KEY-----
                    |(?:password|secret|token|access[_-]?token|api[_-]?key)["']?[\x20\t]{0,8}[:=][\x20\t]{0,8}(?:["']\S{4,}|[a-z0-9_+=/-]{8,}(?:$|[^a-z0-9_+=/.-]))
                    |\b(?:gh[pousr]_|github_pat_|sk-|npm_|xox[baprs]-)[a-z0-9_-]{16,}
                    |\b(?:AKIA|ASIA)[A-Z0-9]{16}\b"#).unwrap()
            });
            let mut buf = vec![0u8; (meta.len() as usize + 257).min(65536)];
            let mut keep = 0;
            loop {
                budget.check()?;
                let n = input.read(&mut buf[keep..])?;
                if n == 0 {
                    break;
                }
                ensure!(!SECRET.is_match(&buf[..keep + n]), BAD);
                output.write_all(&buf[keep..keep + n])?;
                let end = keep + n;
                keep = end.min(256);
                buf.copy_within(end - keep..end, 0);
            }
            ensure!(output.metadata()?.len() == meta.len(), BAD);
            if meta.mode() & 0o111 != 0 {
                output.set_permissions(fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }
}

pub(super) fn valid_source(source: &str, dest: &str) -> bool {
    let src = Path::new(source);
    let Some(path) = source.strip_prefix('/') else {
        return false;
    };
    relative(path)
        && path.contains('/')
        && !matches!(
            path.split('/').next(),
            Some("dev" | "proc" | "sys" | "etc" | "run" | "boot" | "root" | "var")
        )
        && path.split('/').all(|n| {
            safe(n)
                || n == ".venv"
                || (dest == "@cargo" && n == ".cargo")
                || (matches!(dest, "@tools" | "@rustup") && n == ".rustup")
                || (n.starts_with(".tmp")
                    && path.starts_with("tmp/")
                    && n == path.split('/').nth(1).unwrap())
        })
        && std::env::home_dir().as_deref() != Some(src)
}

pub(super) fn stage(root: &Path, deps: &str, budget: &Budget) -> Result<Mounts> {
    let mut mounts = Mounts::default();
    let mut snapshot = Snapshot::default();
    let mut destinations = Vec::<PathBuf>::new();
    for (i, line) in deps
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        let (source, dest) = line
            .split_once("=>")
            .context("Use ABSOLUTE_SOURCE => DEST for each dependency.")?;
        let source = source.trim().trim_end_matches('/');
        let dest = dest.trim();
        let src = Path::new(source);
        ensure!(i < 32 && valid_source(source, dest), BAD);
        ensure!(
            pin(src).is_ok_and(|f| f.metadata().is_ok_and(|m| m.is_dir())),
            "Dependency folder for {} is missing or unsafe. Restore the folder or remove its mapping and save again.",
            destination(dest)
        );
        let out = root.join(format!("dependency{i}"));
        let mut copy = |from: &Path, to: &Path| -> Result<()> {
            if let Err(error) = snapshot.copy(from, to, 0, dest == "@cargo", budget) {
                budget.check()?;
                if storage_full(&error) {
                    anyhow::bail!(SPACE);
                }
                let help = match dest {
                    "@cargo" => {
                        "Check the public Cargo sparse index and cache. Run cargo fetch outside AgentVille or disable the Cargo mapping."
                    }
                    ".venv" | "venv" => {
                        "Rebuild the environment with /usr/bin/python3 and install the required packages outside AgentVille."
                    }
                    _ => BAD,
                };
                anyhow::bail!("Dependency unavailable for {}. {help}", destination(dest));
            }
            Ok(())
        };
        match dest {
            "@rustup" => {
                ensure!(
                    mounts.rust.is_none()
                        && std::env::home_dir().is_some_and(|home| detect::stable(&home) == src),
                    BAD
                );
                mounts.rust = Some(src.to_owned());
            }
            "@cargo" => {
                // Only the public sparse index and compressed crates. Cargo
                // extracts into its own writable registry/src in scratch.
                let registry = if src.ends_with("registry") {
                    src.to_owned()
                } else {
                    src.join("registry")
                };
                ensure!(
                    !mounts
                        .binds
                        .iter()
                        .any(|(_, d)| d.starts_with("/tmp/cargo/")),
                    BAD
                );
                for part in ["index", "cache"] {
                    let source = registry.join(part).join(REGISTRY);
                    let target = out.with_extension(part);
                    copy(&source, &target)?;
                    if part == "index" {
                        fs::write(
                            target.join("config.json"),
                            r#"{"dl":"https://static.crates.io/crates"}"#,
                        )?;
                    }
                    mounts
                        .binds
                        .push((target, format!("/tmp/cargo/registry/{part}/{REGISTRY}")));
                }
            }
            "@tools" => {
                let bin = format!("/tools/{i}/bin");
                if src.ends_with("bin") {
                    copy(src, &out)?;
                    mounts.binds.push((out, bin.clone()));
                } else {
                    copy(src, &out)?;
                    ensure!(out.join("bin").is_dir(), BAD);
                    mounts.binds.push((out, format!("/tools/{i}")));
                }
                mounts.bins.push(bin);
            }
            _ => {
                ensure!(
                    relative(dest)
                        && dest.split('/').all(|n| safe(n) || n == ".venv")
                        && !dest.starts_with('@'),
                    BAD
                );
                let target = root.join("work").join(dest);
                ensure!(
                    !destinations
                        .iter()
                        .any(|p| target.starts_with(p) || p.starts_with(&target)),
                    BAD
                );
                fs::create_dir_all(target.parent().unwrap()).map_err(|e| stage_error(e, BAD))?;
                if target.ends_with(".venv") || target.ends_with("venv") {
                    // Rebuild the interpreter links and config. Activation
                    // scripts and pyvenv.cfg contain absolute host paths.
                    let packages = detect::packages().context(BAD)?;
                    fs::create_dir(&target).map_err(|e| stage_error(e, BAD))?;
                    let installed = target.join(&packages);
                    fs::create_dir_all(installed.parent().unwrap())
                        .map_err(|e| stage_error(e, BAD))?;
                    copy(&src.join(packages), &installed)?;
                    let bin = target.join("bin");
                    fs::create_dir(&bin)?;
                    for name in ["python", "python3"] {
                        symlink("/usr/bin/python3", bin.join(name))?;
                    }
                    if installed.join("pytest/__init__.py").is_file() {
                        let script = bin.join("pytest");
                        fs::write(
                            &script,
                            "#!/usr/bin/env python3\nfrom pytest import console_main\nraise SystemExit(console_main())\n",
                        )?;
                        fs::set_permissions(script, fs::Permissions::from_mode(0o700))?;
                    }
                    fs::write(
                        target.join("pyvenv.cfg"),
                        "home = /usr/bin\ninclude-system-site-packages = true\n",
                    )?;
                    mounts.bins.push(format!("/work/{dest}/bin"));
                } else {
                    copy(src, &target)?;
                }
                destinations.push(target);
            }
        }
    }
    Ok(mounts)
}
