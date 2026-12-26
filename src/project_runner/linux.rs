use super::*;
use anyhow::{Context, anyhow};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{MetadataExt, PermissionsExt},
            process::CommandExt,
        },
    },
    path::Path,
    process::{Child, Command, Stdio},
};

mod dependencies;
mod detect;
pub(crate) use detect::{check_folders, suggestions};
mod seccomp;

const ISOLATION: &str = "Cannot isolate project checks. Check Bubblewrap, Python 3, user namespaces and systemd user memory and task limits.";
const SPACE: &str = "Temporary storage is full or over quota. Free temporary space and retry.";

fn storage_full(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|e| matches!(e.raw_os_error(), Some(libc::EDQUOT | libc::ENOSPC)))
}

fn stage_error(error: io::Error, fallback: &str) -> anyhow::Error {
    if storage_full(&error.into()) {
        anyhow!(SPACE)
    } else {
        anyhow!("{fallback}")
    }
}

const OUTPUT: usize = 256 * 1024;

// This interpreter is always distro Python in isolated mode. Until the handshake
// completes, neither a project file nor a mapped tool may execute. A dead app
// closes stdin even if it died before Bubblewrap armed its parent-death signal.
// Only the supervisor writes stdout. Both command streams share the other pipe.
const SUPERVISOR: &str = r#"
import json, os, subprocess, sys
os.write(1, b'R')
if os.read(0, 1) != b'1':
    os._exit(125)
os.environ['PATH'] = sys.argv[1]
if os.path.isdir('/rust/lib'):
    os.environ['LD_LIBRARY_PATH'] = '/rust/lib'
for line, args in enumerate(json.loads(sys.argv[2]), 1):
    cwd = '/work'
    if os.path.basename(args[0]) == 'cargo' and os.path.isfile('Cargo.toml') and not os.path.exists('Cargo.lock'):
        # Cargo writes a lock next to its manifest even for a dependency-free
        # crate. Keep only the new lock in scratch, with links to the inputs.
        cwd = '/tmp/package'
        if not os.path.exists(cwd):
            os.mkdir(cwd)
            for name in os.listdir('/work'):
                os.symlink('/work/' + name, cwd + '/' + name)
    try:
        code = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, stdout=2).returncode
    except OSError:
        os.write(1, bytes([line]))
        os._exit(125)
    if code:
        break
os.write(1, b'D')
os._exit(code if code >= 0 else 128 - code)
"#;

// Match distribution library names only, never arbitrary files under lib/.
static SHARED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"^lib(?:LLVM(?:\.so\.|-)[0-9.]+-rust-[0-9.]+-stable(?:\.so)?|rustc_driver-[0-9a-f]{16}\.so)$").unwrap()
});
static NATIVE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"^lib[a-zA-Z0-9_]+-[a-f0-9]{16}\.(rlib|rmeta|a|so)$").unwrap()
});

fn runtime(cmd: &mut Command, rust: Option<&Path>) -> Result<Vec<File>> {
    let mut inputs = Vec::new();
    let python = fs::canonicalize("/usr/bin/python3")?;
    let minor = python
        .to_str()
        .and_then(|p| p.strip_prefix("/usr/bin/python3."))
        .context(ISOLATION)?;
    ensure!(
        !minor.is_empty() && minor.bytes().all(|b| b.is_ascii_digit()),
        ISOLATION
    );
    let arch = std::env::consts::ARCH;
    for path in [
        "/usr/bin",
        &format!("/usr/lib/{arch}-linux-gnu"),
        &format!("/usr/lib/python3.{minor}"),
    ] {
        cmd.args(["--ro-bind", path, path]);
    }
    for path in [
        "/usr/lib64",
        "/usr/include",
        "/usr/lib/gcc",
        "/usr/libexec/gcc",
        "/usr/lib/cargo/bin/coreutils",
        "/usr/lib/node_modules/npm",
        "/usr/share/nodejs",
        "/usr/lib/git-core",
        "/usr/lib/python3/dist-packages/pygments",
        "/usr/share/zoneinfo",
    ] {
        cmd.args(["--ro-bind-try", path, path]);
    }
    for (source, dest) in [
        ("usr/bin", "/bin"),
        ("usr/lib", "/lib"),
        ("usr/lib64", "/lib64"),
        ("/usr/bin/gcc", "/etc/alternatives/cc"),
        ("/usr/bin/g++", "/etc/alternatives/c++"),
    ] {
        cmd.args(["--symlink", source, dest]);
    }
    #[cfg(target_arch = "aarch64")]
    cmd.args([
        "--symlink",
        "aarch64-linux-gnu/ld-linux-aarch64.so.1",
        "/usr/lib/ld-linux-aarch64.so.1",
    ]);
    for path in ["/dev/null", "/dev/zero", "/dev/urandom", "/dev/random"] {
        cmd.args(["--dev-bind", path, path]);
    }
    // No procfs (including mountinfo, process environments or host paths).
    // Use the system linker because Rust's lld wrapper needs /proc/self/exe.
    if let Some(stable) = rust {
        // Pass pinned distribution files only. No user configuration,
        // other targets, docs, symlinks or arbitrary files under rustup.
        let native = format!("lib/rustlib/{arch}-unknown-linux-gnu/lib");
        for part in ["bin", "lib", &native] {
            let dir = stable.join(part);
            let folder = dependencies::pin(&dir)?;
            ensure!(folder.metadata()?.is_dir(), ISOLATION);
            for entry in fs::read_dir(format!("/proc/self/fd/{}", folder.as_raw_fd()))? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let include = match part {
                    "bin" => matches!(
                        name,
                        "cargo"
                            | "rustc"
                            | "rustdoc"
                            | "rustfmt"
                            | "cargo-fmt"
                            | "clippy-driver"
                            | "cargo-clippy"
                    ),
                    "lib" => SHARED.is_match(name),
                    _ => NATIVE.is_match(name),
                };
                if include {
                    let file = dependencies::pin(&dir.join(name))?;
                    ensure!(
                        file.metadata()?.is_file()
                            && file.metadata()?.nlink() == 1
                            && inputs.len() < 256,
                        ISOLATION
                    );
                    cmd.arg("--ro-bind-fd")
                        .arg(file.as_raw_fd().to_string())
                        .arg(format!("/rust/{part}/{name}"));
                    inputs.push(file);
                }
            }
        }
        #[cfg(target_arch = "x86_64")]
        cmd.args(["--setenv", "RUSTFLAGS", "-C linker-features=-lld"]);
    }
    Ok(inputs)
}

fn launch(work: &Path, commands: &[Vec<String>], deps: &dependencies::Mounts) -> Result<Command> {
    // A scope execs bwrap in place, preserving our direct parent relationship.
    let mut cmd = Command::new("/usr/bin/systemd-run");
    cmd.env_clear()
        .env("PATH", "/usr/bin")
        .env(
            "XDG_RUNTIME_DIR",
            format!("/run/user/{}", unsafe { libc::getuid() }),
        )
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args([
            "--user",
            "--scope",
            "--quiet",
            "--collect",
            "-p",
            "TasksMax=128",
            "-p",
            "MemoryMax=1G",
            "-p",
            "MemorySwapMax=0",
            "-p",
            "CPUQuota=200%",
            "/usr/bin/bwrap",
            "--unshare-all",
            "--unshare-user",
            "--unshare-cgroup",
            "--disable-userns",
            "--assert-userns-disabled",
            "--cap-drop",
            "ALL",
            "--die-with-parent",
            "--clearenv",
            "--hostname",
            "check",
            "--size",
            "805306368",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/tmp/home",
            "--dir",
            "/tmp/cargo",
        ]);
    let mut inputs = runtime(&mut cmd, deps.rust.as_deref())?;
    cmd.arg("--ro-bind").arg(work).arg("/work");
    let path = deps.attach(&mut cmd);
    for (key, value) in [
        ("HOME", "/tmp/home"),
        ("PATH", "/usr/bin"),
        ("LANG", "C.UTF-8"),
        ("TMPDIR", "/tmp"),
        ("CARGO_HOME", "/tmp/cargo"),
        ("CARGO_TARGET_DIR", "/tmp/target"),
        ("CARGO_NET_OFFLINE", "true"),
        ("CARGO_BUILD_JOBS", "2"),
        ("npm_config_offline", "true"),
        ("npm_config_cache", "/tmp/npm"),
        ("PIP_NO_INDEX", "1"),
        ("PYTEST_ADDOPTS", "-o cache_dir=/tmp/pytest-cache"),
        ("PYTHONDONTWRITEBYTECODE", "1"),
        ("GOCACHE", "/tmp/go"),
        ("GOPROXY", "off"),
    ] {
        cmd.args(["--setenv", key, value]);
    }
    let mut filter = tempfile::tempfile()?;
    filter.write_all(&seccomp::filter())?;
    filter.rewind()?;
    cmd.arg("--seccomp")
        .arg(filter.as_raw_fd().to_string())
        .args([
            "--chdir",
            "/work",
            "--remount-ro",
            "/",
            "--",
            "/usr/bin/python3",
            "-I",
            "-S",
            "-B",
            "-c",
            SUPERVISOR,
        ])
        .arg(path)
        .arg(serde_json::to_string(commands)?);
    inputs.push(filter);
    let parent = std::process::id();
    // SAFETY: only raw syscalls and async-signal-safe operations after fork.
    unsafe {
        cmd.pre_exec(move || prepare(&inputs, parent));
    }
    Ok(cmd)
}

fn prepare(inputs: &[File], parent: u32) -> io::Result<()> {
    // Leave Rust's exec error channel CLOEXEC, pass only explicit jail inputs.
    unsafe {
        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == -1
            || libc::getppid() as u32 != parent
            || libc::setsid() == -1
            || libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == -1
            || libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            ) == -1
        {
            return Err(io::Error::last_os_error());
        }
        for file in inputs {
            if libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
        }
        for (resource, limit) in [
            (libc::RLIMIT_CORE, 0),
            (libc::RLIMIT_CPU, 120),
            (libc::RLIMIT_FSIZE, 256 << 20),
            (libc::RLIMIT_NOFILE, 1024),
        ] {
            let bounds = libc::rlimit {
                rlim_cur: limit,
                rlim_max: limit,
            };
            if libc::setrlimit(resource, &bounds) == -1 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

// systemd may accept properties even if a controller isn't delegated.
fn limited(pid: u32) -> Result<()> {
    let group = fs::read_to_string(format!("/proc/{pid}/cgroup"))?;
    let rel = group.trim().strip_prefix("0::/").context(ISOLATION)?;
    ensure!(relative(rel) && rel.ends_with(".scope"), ISOLATION);
    let root = Path::new("/sys/fs/cgroup").join(rel);
    for (file, max) in [
        ("memory.max", 1 << 30),
        ("pids.max", 128),
        ("memory.swap.max", 0),
    ] {
        ensure!(
            fs::read_to_string(root.join(file))?.trim().parse::<u64>()? <= max,
            ISOLATION
        );
    }
    Ok(())
}

fn collect(child: &mut Child, budget: &Budget, commands: &[Vec<String>]) -> Result<(i32, String)> {
    let mut control = child.stdout.take().unwrap();
    let mut output = child.stderr.take().unwrap();
    for fd in [control.as_raw_fd(), output.as_raw_fd()] {
        // SAFETY: the parent owns these pipe readers.
        ensure!(
            unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } != -1,
            ISOLATION
        );
    }
    let mut status = Vec::new();
    let mut data = Vec::new();
    let mut buf = [0; 8192];
    loop {
        budget.check()?;
        let mut eof = true;
        let mut progress = false;
        for (pipe, bytes) in [
            (&mut control as &mut dyn Read, &mut status),
            (&mut output, &mut data),
        ] {
            match pipe.read(&mut buf) {
                Ok(0) => continue,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    progress = true;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => anyhow::bail!(ISOLATION),
            }
            eof = false;
        }
        ensure!(
            data.len() <= OUTPUT && status.len() <= 2,
            "Project check exceeded the output limit."
        );
        if status == b"R"
            && let Some(mut stdin) = child.stdin.take()
        {
            limited(child.id()).map_err(|_| anyhow!(ISOLATION))?;
            stdin.write_all(b"1").map_err(|_| anyhow!(ISOLATION))?;
        }
        if eof && let Some(exit) = child.try_wait().map_err(|_| anyhow!(ISOLATION))? {
            if let [b'R', line @ 1..=32] = status[..] {
                let name = commands
                    .get(line as usize - 1)
                    .and_then(|args| args.first())
                    .and_then(|cmd| cmd.rsplit('/').next())
                    .and_then(|s| identifier(s))
                    .unwrap_or("the selected program");
                let remedy = match name {
                    "cargo" | "rustc" | "rustdoc" => {
                        "Install stable Rust with rustup and enable Stable Rust."
                    }
                    "node" | "npm" | "npx" => {
                        "Install system Node.js and npm in /usr/bin or map their bin folder to @tools."
                    }
                    "pytest" | "python" | "python3" => {
                        "Create .venv with /usr/bin/python3, install the required packages there and enable the project environment."
                    }
                    _ => "Check its name and interpreter or map an installed bin folder to @tools.",
                };
                anyhow::bail!(
                    "Missing executable or interpreter for {name} (command {line}). {remedy} Save and review again."
                );
            }
            ensure!(status == b"RD" && child.stdin.is_none(), ISOLATION);
            return Ok((
                exit.code().context(ISOLATION)?,
                String::from_utf8_lossy(&data).into_owned(),
            ));
        }
        if !progress {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

pub(super) fn execute(
    files: &Map,
    assets: &Assets,
    commands: &[Vec<String>],
    deps: &str,
    budget: &Budget,
) -> Result<(i32, String)> {
    for tool in ["python3", "bwrap", "systemd-run"] {
        ensure!(
            Path::new("/usr/bin").join(tool).is_file(),
            "Missing system tool {tool}. Install it in /usr/bin to run isolated checks."
        );
    }
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .map_err(|e| stage_error(e, ISOLATION))?;
    let work = dir.path().join("work");
    fs::create_dir(&work).map_err(|e| stage_error(e, ISOLATION))?;
    for (path, body) in files {
        budget.check()?;
        let file = work.join(path);
        fs::create_dir_all(file.parent().unwrap())
            .and_then(|_| fs::write(&file, body))
            .and_then(|_| {
                if body.starts_with("#!") {
                    fs::set_permissions(&file, fs::Permissions::from_mode(0o700))
                } else {
                    Ok(())
                }
            })
            .map_err(|e| {
                stage_error(
                    e,
                    "Cannot stage project files. Check for conflicting paths.",
                )
            })?;
    }
    let mounts = assets
        .stage(&work, || budget.check())
        .and_then(|()| dependencies::stage(dir.path(), deps, budget))
        .map_err(|error| {
            if storage_full(&error) {
                anyhow!(SPACE)
            } else {
                error
            }
        })?;
    budget.check()?;
    let mut child = launch(&work, commands, &mounts)
        .and_then(|mut cmd| Ok(cmd.spawn()?))
        .map_err(|_| anyhow!(ISOLATION))?;
    supervise(&mut child, budget, commands)
}

fn supervise(
    child: &mut Child,
    budget: &Budget,
    commands: &[Vec<String>],
) -> Result<(i32, String)> {
    let result = collect(child, budget, commands);
    if result.is_err() && !matches!(child.try_wait(), Ok(Some(_))) {
        // The unreaped session leader still owns this group. Killing namespace
        // PID 1 also kills descendants which created new sessions.
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
        let _ = child.wait();
    }
    result
}

#[cfg(test)]
mod lifecycle;
