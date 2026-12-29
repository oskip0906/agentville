use super::*;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
};

const MISSING: &str = "The packaged ChatGPT helper is missing or damaged.";
const START: &str = "Could not start the private ChatGPT helper.";

// SHA-256 of the unmodified executables in openai/codex rust-v0.180.0.
// A universal macOS package contains both individually pinned executables.
fn artifact(os: &str, arch: &str) -> Result<(&'static str, &'static str)> {
    Ok(match (os, arch) {
        ("macos", "aarch64") => (
            "codex-app-server-aarch64-apple-darwin",
            "8144612c4c284301bc974923af803078b97d13a98a84ae0c326e2bd34752ed89",
        ),
        ("macos", "x86_64") => (
            "codex-app-server-x86_64-apple-darwin",
            "67249598fc74328daf84ebfb9a9565a483f0ae2a608f87691900ec059e458eec",
        ),
        ("linux", "x86_64") => (
            "codex-app-server-x86_64-unknown-linux-musl",
            "05cae16f659b69f0e5f2c485c332f7b10e93bb4bc055cb7bf82d7f2dc1f0c313",
        ),
        ("windows", "x86_64") => (
            "codex-app-server-x86_64-pc-windows-msvc.exe",
            "18a9ac0a102050885511ed79ddf52617c18343a04a10887230f542ab410a4ccc",
        ),
        _ => bail!(MISSING),
    })
}

pub(super) fn locate() -> Result<(PathBuf, &'static str)> {
    let (name, pin) = artifact(env::consts::OS, env::consts::ARCH)?;
    let path = env::current_exe()
        .map_err(|_| anyhow!(MISSING))?
        .with_file_name(name);
    let meta = path.symlink_metadata().map_err(|_| anyhow!(MISSING))?;
    ensure!(path.is_absolute() && meta.is_file(), MISSING);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(meta.permissions().mode() & 0o111 != 0, MISSING);
    }
    Ok((path, pin))
}

fn verify(path: &Path, pin: &str, req: &Request<'_>) -> Result<()> {
    let mut file = fs::File::open(path).map_err(|_| anyhow!(MISSING))?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        req.check()?;
        let n = file.read(&mut buf).map_err(|_| anyhow!(MISSING))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    ensure!(format!("{:x}", hash.finalize()) == pin, MISSING);
    Ok(())
}

pub(super) const DISABLED: &[&str] = &[
    "api_key_model_discovery",
    "apps",
    "auth_elicitation",
    "hooks",
    "memories",
    "multi_agent",
    "plugins",
    "remote_control",
    "remote_plugin",
    "search_tool",
    "shell_snapshot",
    "shell_tool",
    "tool_suggest",
];

fn command(exe: &Path, root: &Path, home: &Path, cwd: &Path) -> Result<Command> {
    #[cfg(unix)]
    let system = PathBuf::from("/etc/codex");
    #[cfg(windows)]
    let system = PathBuf::from(env::var_os("ProgramData").context(INVALID)?).join("OpenAI/Codex");
    for name in ["config.toml", "managed_config.toml", "requirements.toml"] {
        ensure!(
            matches!(system.join(name).symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            INVALID
        );
    }
    let mut cmd = crate::desktop_cli::isolated(exe, cwd);
    cmd.env("HOME", root)
        .env("USERPROFILE", root)
        .env("APPDATA", root)
        .env("LOCALAPPDATA", root)
        .env("TMPDIR", root)
        .env("PATH", "")
        .env("CODEX_HOME", home)
        .env("CODEX_SQLITE_HOME", home)
        .env("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED", "1")
        .env("RUST_LOG", "off")
        .args([
            "--listen",
            "stdio://",
            "--strict-config",
            "--forced-login-method",
            "chatgpt",
            "--log-dir",
        ])
        .arg(home);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    for option in [
        r#"cli_auth_credentials_store="ephemeral""#,
        r#"mcp_oauth_credentials_store="file""#,
        r#"model_provider="agentville""#,
        r#"model_providers.agentville.name="OpenAI""#,
        "model_providers.agentville.requires_openai_auth=true",
        "model_providers.agentville.supports_websockets=false",
        "model_providers.agentville.request_max_retries=0",
        "model_providers.agentville.stream_max_retries=0",
        r#"approval_policy="never""#,
        r#"sandbox_mode="read-only""#,
        r#"web_search="disabled""#,
        r#"history.persistence="none""#,
        "project_root_markers=[]",
        "project_doc_max_bytes=0",
        "thread_unload_delay_secs=1",
        "allow_login_shell=false",
        "include_environment_context=false",
        "include_apps_instructions=false",
        "analytics.enabled=false",
        "feedback.enabled=false",
        "check_for_update_on_startup=false",
    ] {
        cmd.args(["-c", option]);
    }
    for feature in DISABLED {
        cmd.arg("-c").arg(format!("features.{feature}=false"));
    }
    Ok(cmd)
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            #[cfg(unix)]
            // SAFETY: the live child leads its own process group.
            unsafe {
                libc::kill(-(self.0.id() as i32), libc::SIGKILL);
            }
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

pub(super) struct Server {
    process: Process,
    _root: tempfile::TempDir,
    pub home: PathBuf,
    pub cwd: PathBuf,
    pub wire: Wire,
    pub models: Vec<String>,
}

impl Server {
    pub fn running(&mut self) -> bool {
        matches!(self.process.0.try_wait(), Ok(None))
    }

    pub fn start(req: &Request<'_>) -> Result<Self> {
        ensure!(!cfg!(test), "Tests require synthetic RPC.");
        let (exe, pin) = locate()?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("agentville-account-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let root = builder.tempdir().context(START)?;
        let base = root.path().canonicalize().context(START)?;
        let home = base.join("codex");
        let cwd = base.join("work");
        fs::create_dir(&home).context(START)?;
        fs::create_dir(&cwd).context(START)?;
        let mut cmd = command(&exe, &base, &home, &cwd)?;
        verify(&exe, pin, req)?;
        let mut process = Process(
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| anyhow!(START))?,
        );
        let stdin = process.0.stdin.take().context(START)?;
        let stdout = process.0.stdout.take().context(START)?;
        let wire = pipes(stdin, stdout).context(START)?;
        Ok(Self {
            process,
            _root: root,
            home,
            cwd,
            wire,
            models: Vec::new(),
        })
    }
}

// Bound both queues. Blocking pipe I/O never prevents cancellation or timeout.
fn pipes(
    mut stdin: impl Write + Send + 'static,
    stdout: impl Read + Send + 'static,
) -> std::io::Result<Wire> {
    let (outbound, writes) = mpsc::sync_channel::<Vec<u8>>(4);
    let (reads, inbound) = mpsc::sync_channel(8);
    thread::Builder::new().spawn(move || {
        for line in writes {
            if stdin.write_all(&line).and_then(|_| stdin.flush()).is_err() {
                break;
            }
        }
    })?;
    thread::Builder::new().spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            if reader
                .by_ref()
                .take(512 * 1024)
                .read_until(b'\n', &mut line)
                .is_err()
                || line.last() != Some(&b'\n')
                || reads.send(line).is_err()
            {
                break;
            }
        }
    })?;
    Ok(Wire {
        outbound,
        inbound,
        serial: 0,
        retired: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_targets_only_and_tampering_fails_closed() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("helper");
        fs::write(&path, b"fixture").unwrap();
        let req = Request {
            cancel: &AtomicBool::new(false),
            deadline: Instant::now() + DEADLINE,
        };
        let expected = format!("{:x}", Sha256::digest(b"fixture"));
        verify(&path, &expected, &req).unwrap();
        fs::write(&path, b"changed").unwrap();
        assert!(verify(&path, &expected, &req).is_err());
        let mut pins = std::collections::HashSet::new();
        for (os, arch, suffix) in [
            ("macos", "aarch64", "aarch64-apple-darwin"),
            ("macos", "x86_64", "x86_64-apple-darwin"),
            ("windows", "x86_64", "x86_64-pc-windows-msvc.exe"),
            ("linux", "x86_64", "x86_64-unknown-linux-musl"),
        ] {
            let (name, pin) = artifact(os, arch).unwrap();
            assert_eq!(name, format!("codex-app-server-{suffix}"));
            assert!(pins.insert(pin));
            assert!(pin.len() == 64 && pin.bytes().all(|c| c.is_ascii_hexdigit()));
            assert!(verify(&path, pin, &req).is_err());
        }
        assert!(artifact("linux", "aarch64").is_err());
        assert!(artifact("unknown", "x86_64").is_err());
    }

    #[test]
    fn private_transport_rejects_incomplete_or_oversized_frames() {
        for frame in [b"{}".to_vec(), vec![b'x'; 512 * 1024]] {
            let wire = pipes(std::io::sink(), std::io::Cursor::new(frame)).unwrap();
            assert!(matches!(
                wire.inbound.recv_timeout(Duration::from_secs(1)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ));
        }
    }
}
