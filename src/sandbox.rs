//! Offline Python checks. Never fall back to running the supplied program on the host.
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};

fn filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".py") else {
        return false;
    };
    (1..=48).contains(&stem.len())
        && !stem.as_bytes()[0].is_ascii_digit()
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn parse(command: &str) -> Result<Vec<&str>> {
    ensure!(command.len() <= 1024, "Command too long");
    let words: Vec<_> = command.split(' ').collect();
    ensure!(
        matches!(&words[..], ["python3", file, ..] if filename(file))
            && words[2..].iter().all(|arg| !arg.is_empty()
                && *arg != ".."
                && arg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-=".contains(&b))),
        "Expected python3 name.py followed by optional space-separated simple arguments"
    );
    Ok(words)
}

pub fn validate(command: &str) -> Result<()> {
    parse(command).map(drop)
}

pub fn available() -> bool {
    let files = BTreeMap::from([("probe.py".into(), "print('ready')".into())]);
    matches!(run(&files, "python3 probe.py", &AtomicBool::new(false)), Ok((true, out)) if out == "ready\n")
}

pub fn run(
    files: &BTreeMap<String, String>,
    command: &str,
    cancel: &AtomicBool,
) -> Result<(bool, String)> {
    let words = parse(command)?;
    ensure!(
        files.len() <= 2
            && files.contains_key(words[1])
            && files
                .iter()
                .all(|(name, body)| filename(name) && body.len() <= 2048),
        "Expected the named Python file and at most one sibling, each at most 2048 bytes"
    );
    ensure!(!cancel.load(Ordering::Acquire), "Sandbox cancelled");

    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    return linux::execute(files, &words[1..], cancel);

    #[cfg(not(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    anyhow::bail!("Python isolation unavailable on this platform")
}

#[cfg(all(
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux {
    use super::*;
    use anyhow::Context;
    use std::{
        fs,
        io::{self, PipeReader, Read, Write},
        os::{fd::AsRawFd, unix::process::CommandExt},
        path::Path,
        process::{Child, Command, ExitStatus, Stdio},
        time::{Duration, Instant},
    };

    #[cfg(target_arch = "x86_64")]
    const ABI: (&str, &str, u32) = (
        "x86_64-linux-gnu",
        "/lib64/ld-linux-x86-64.so.2",
        0xc000003e,
    );
    #[cfg(target_arch = "aarch64")]
    const ABI: (&str, &str, u32) = (
        "aarch64-linux-gnu",
        "/lib/ld-linux-aarch64.so.1",
        0xc00000b7,
    );

    // Classic BPF, native sock_filter layout. Reject alternate ABIs before
    // interpreting syscall numbers. No clone/fork, sockets, IPC, namespaces,
    // process control, descriptor passing, memfd or asynchronous kernel I/O.
    fn filter() -> Vec<u8> {
        use libc::*;
        let mut bytes = Vec::new();
        let mut emit = |code: u32, yes, no, value: u32| {
            bytes.extend((code as u16).to_ne_bytes());
            bytes.extend([yes, no]);
            bytes.extend(value.to_ne_bytes());
        };
        emit(BPF_LD | BPF_W | BPF_ABS, 0, 0, 4); // seccomp_data.arch
        emit(BPF_JMP | BPF_JEQ | BPF_K, 1, 0, ABI.2);
        emit(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_KILL_PROCESS);
        emit(BPF_LD | BPF_W | BPF_ABS, 0, 0, 0); // seccomp_data.nr
        for syscall in [
            // bwrap installs this immediately before exec. Only the loader,
            // interpreter and its system runtime are mounted executable.
            SYS_execve,
            SYS_exit,
            SYS_exit_group,
            // bwrap applies this filter to its namespace init too. It must
            // reap Python. Python cannot create children of its own.
            SYS_wait4,
            SYS_read,
            SYS_write,
            SYS_writev,
            SYS_pread64,
            SYS_close,
            SYS_lseek,
            SYS_openat,
            SYS_fstat,
            SYS_newfstatat,
            SYS_statx,
            SYS_getdents64,
            SYS_readlinkat,
            SYS_faccessat,
            SYS_faccessat2,
            SYS_getcwd,
            SYS_brk,
            SYS_mmap,
            SYS_munmap,
            SYS_mprotect,
            SYS_mremap,
            SYS_madvise,
            SYS_rt_sigaction,
            SYS_rt_sigprocmask,
            SYS_rt_sigreturn,
            SYS_sigaltstack,
            SYS_getuid,
            SYS_getgid,
            SYS_geteuid,
            SYS_getegid,
            SYS_getpid,
            SYS_gettid,
            SYS_set_tid_address,
            SYS_set_robust_list,
            SYS_rseq,
            SYS_futex,
            SYS_getrandom,
            SYS_clock_gettime,
            SYS_clock_nanosleep,
            SYS_nanosleep,
            SYS_gettimeofday,
            SYS_sched_yield,
            SYS_getrusage,
            SYS_times,
            #[cfg(target_arch = "x86_64")]
            SYS_arch_prctl,
            #[cfg(target_arch = "x86_64")]
            SYS_readlink,
            #[cfg(target_arch = "x86_64")]
            SYS_access,
        ] {
            emit(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, syscall as u32);
            emit(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ALLOW);
        }
        // CPython checks descriptor flags and sets close-on-exec. Inspect
        // the low word of args[1] rather than permitting arbitrary commands
        // (including file locks on the shared system library files).
        for (syscall, commands) in [
            (
                SYS_fcntl,
                &[F_GETFD as u32, F_SETFD as u32, F_GETFL as u32][..],
            ),
            (SYS_ioctl, &[FIOCLEX as u32][..]),
        ] {
            let skip = 2 + 2 * commands.len() as u8;
            emit(BPF_JMP | BPF_JEQ | BPF_K, 0, skip, syscall as u32);
            emit(BPF_LD | BPF_W | BPF_ABS, 0, 0, 24);
            for &op in commands {
                emit(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, op);
                emit(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ALLOW);
            }
            emit(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ERRNO | EPERM as u32);
        }
        emit(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ERRNO | EPERM as u32);
        bytes
    }

    fn runtime(cmd: &mut Command) -> Result<()> {
        // Support distro CPython with a separate, versioned stdlib. Never
        // mount /usr, a general-purpose library directory, or a virtualenv.
        let python = fs::canonicalize("/usr/bin/python3")?;
        let minor = python
            .to_str()
            .and_then(|p| p.strip_prefix("/usr/bin/python3."))
            .context("Unsupported Python layout")?;
        ensure!(
            !minor.is_empty() && minor.bytes().all(|b| b.is_ascii_digit()),
            "Invalid Python version"
        );
        let stdlib = format!("/usr/lib/python3.{minor}");
        for extra in ["site-packages", "dist-packages"] {
            ensure!(
                !Path::new(&stdlib).join(extra).try_exists()?,
                "Expected a system-only standard library"
            );
        }
        cmd.arg("--ro-bind")
            .arg(python)
            .arg("/usr/bin/python3")
            .args(["--ro-bind", &stdlib, &stdlib, "--ro-bind", ABI.1, ABI.1]);
        for lib in ["libc.so.6", "libm.so.6", "libexpat.so.1", "libz.so.1"] {
            let path = format!("/lib/{}/{lib}", ABI.0);
            cmd.args(["--ro-bind", &path, &path]);
        }
        Ok(())
    }

    // Each input is smaller than a single Linux pipe buffer. The writer is
    // dropped before spawn. No user-named host paths or staging files.
    fn input(bytes: &[u8]) -> io::Result<PipeReader> {
        let (reader, mut writer) = io::pipe()?;
        writer.write_all(bytes)?;
        Ok(reader)
    }

    fn prepare(inputs: &[PipeReader]) -> io::Result<()> {
        // Called after fork in a multithreaded process. Only async-signal-safe
        // operations and raw Linux syscalls here. Preserve Rust's CLOEXEC
        // spawn error channel until exec, explicitly passing only jail inputs.
        unsafe {
            if libc::setsid() == -1
                || libc::syscall(
                    libc::SYS_close_range,
                    3u32,
                    u32::MAX,
                    libc::CLOSE_RANGE_CLOEXEC,
                ) == -1
            {
                return Err(io::Error::last_os_error());
            }
            for fd in inputs {
                if libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
            for (resource, limit) in [
                (libc::RLIMIT_CORE, 0),
                (libc::RLIMIT_CPU, 1),
                (libc::RLIMIT_AS, 128 << 20),
                (libc::RLIMIT_FSIZE, 4096),
                (libc::RLIMIT_NOFILE, 64),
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

    // The app can exit before bwrap arms --die-with-parent. Do not load any
    // submission until the app acknowledges a ready byte from inside the
    // jail. Isolated mode keeps /work off the bootstrap's import path. Exec
    // preserves the jail and restores normal script/argv/import semantics.
    const BOOTSTRAP: &str = r#"
import os, sys
os.write(1, b'\0')
if os.read(0, 1) != b'1':
    os._exit(125)
os.execv('/usr/bin/python3', ['/usr/bin/python3', '-E', '-S', '-B', *sys.argv[1:]])
"#;

    pub(super) fn command(files: &BTreeMap<String, String>, args: &[&str]) -> Result<Command> {
        let mut cmd = Command::new("/usr/bin/bwrap");
        cmd.env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .args([
                "--unshare-all",
                "--unshare-user",
                "--unshare-cgroup",
                "--disable-userns",
                "--assert-userns-disabled",
                "--cap-drop",
                "ALL",
                // Keep bwrap as namespace PID 1. A security profile change
                // on exec can clear Python's parent-death signal. The init
                // never execs, and its death tears down the PID namespace.
                "--die-with-parent",
                "--clearenv",
                "--hostname",
                "sandbox",
            ]);
        runtime(&mut cmd)?;
        let mut inputs = vec![input(&filter())?];
        cmd.arg("--seccomp").arg(inputs[0].as_raw_fd().to_string());
        for (name, source) in files {
            let fd = input(source.as_bytes())?;
            cmd.args(["--perms", "0444", "--file"])
                .arg(fd.as_raw_fd().to_string())
                .arg(format!("/work/{name}"));
            inputs.push(fd);
        }
        cmd.args([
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
            BOOTSTRAP,
        ])
        .args(args);
        // SAFETY: prepare performs no allocation, locking or unwinding.
        unsafe {
            cmd.pre_exec(move || prepare(&inputs));
        }
        Ok(cmd)
    }

    pub(super) fn execute(
        files: &BTreeMap<String, String>,
        args: &[&str],
        cancel: &AtomicBool,
    ) -> Result<(bool, String)> {
        let mut child = command(files, args)?
            .spawn()
            .context("Cannot start isolated Python")?;
        let result = collect(&mut child, cancel);
        if result.is_err() {
            // collect never returns an error after reaping. Our session
            // leader therefore still owns this process group. Kill the
            // monitor, namespace init and interpreter together.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.wait();
        }
        let (status, out, err) = result?;
        if status.success() {
            ensure!(child.stdin.is_none(), "Sandbox exited before startup");
            Ok((
                true,
                String::from_utf8(out).context("Invalid UTF-8 on stdout")?,
            ))
        } else {
            let text = |v| String::from_utf8(v).unwrap_or_else(|_| "[invalid UTF-8]".into());
            Ok((false, format!("{status}\n{}{}", text(err), text(out))))
        }
    }

    fn nonblocking(pipe: &impl AsRawFd) -> io::Result<()> {
        // SAFETY: freshly created read end owned by the parent.
        if unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn collect(child: &mut Child, cancel: &AtomicBool) -> Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        nonblocking(&stdout)?;
        nonblocking(&stderr)?;
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            ensure!(!cancel.load(Ordering::Acquire), "Sandbox cancelled");
            ensure!(Instant::now() < deadline, "Sandbox timed out");
            let mut eof = true;
            let mut progress = false;
            for (pipe, data) in [
                (&mut stdout as &mut dyn Read, &mut out),
                (&mut stderr, &mut err),
            ] {
                match pipe.read(&mut buffer) {
                    Ok(0) => continue,
                    Ok(n) => {
                        data.extend_from_slice(&buffer[..n]);
                        progress = true;
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(e) => return Err(e.into()),
                }
                eof = false;
            }
            if !out.is_empty()
                && let Some(mut ack) = child.stdin.take()
            {
                ensure!(out == [0], "Invalid sandbox startup response");
                out.clear();
                ensure!(!cancel.load(Ordering::Acquire), "Sandbox cancelled");
                ensure!(Instant::now() < deadline, "Sandbox timed out");
                // One byte on a fresh pipe cannot fill it. Dropping the
                // writer immediately leaves the actual script at EOF.
                ack.write_all(b"1")?;
            }
            ensure!(
                out.len() + err.len() <= 16 * 1024,
                "Sandbox output limit exceeded"
            );
            if eof && let Some(status) = child.try_wait()? {
                return Ok((status, out, err));
            }
            if !progress {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripts(body: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("main.py".into(), body.into())])
    }

    #[test]
    fn grammar_and_file_limits() {
        validate("python3 _1.py --count=3 -1 +2.5").unwrap();
        validate(&format!("python3 {}.py", "a".repeat(48))).unwrap();
        for invalid in [
            "",
            "python main.py",
            "python3",
            "python3 -c print",
            "python3 -m main",
            "python3 ../a.py",
            "python3 /a.py",
            "python3 2.py",
            "python3 a-b.py",
            "python3 a.py;id",
            "python3 a.py | id",
            "python3 a.py $(id)",
            "python3 a.py\nid",
            "python3 a.py 'arg'",
            "python3 a.py a/b",
            "python3 a.py\0",
            "python3 a.py ",
            "python3 a.py  b",
            "python3 a.py\tb",
            "python3 café.py",
            "python3 x.py.py",
        ] {
            assert!(validate(invalid).is_err(), "{invalid:?}");
        }
        assert!(validate(&format!("python3 {}.py", "a".repeat(49))).is_err());
        let invalid = |files| {
            assert!(run(&files, "python3 main.py", &AtomicBool::new(false)).is_err());
        };
        invalid(BTreeMap::new());
        invalid(scripts(&"é".repeat(1025)));
        let mut files = scripts("");
        files.insert("../outside.py".into(), String::new());
        invalid(files);
        let mut files = scripts("");
        files.insert("a.py".into(), String::new());
        files.insert("b.py".into(), String::new());
        invalid(files);
        assert!(run(&scripts(""), "python3 main.py", &AtomicBool::new(true)).is_err());
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn no_host_fallback() {
        assert!(!available());
        assert!(run(&scripts(""), "python3 main.py", &AtomicBool::new(false)).is_err());
    }

    #[cfg(target_os = "linux")]
    fn jailed(body: &str) -> Result<(bool, String)> {
        run(&scripts(body), "python3 main.py", &AtomicBool::new(false))
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires real Bubblewrap, user namespaces and distro CPython"]
    fn real_runtime() {
        let mut files = scripts(
            "import sys, helper\nprint('warning', file=sys.stderr)\nprint(helper.value, sys.argv[1:], ' ')",
        );
        files.insert(
            "helper.py".into(),
            format!("value = 42\n#{}", "x".repeat(2036)),
        );
        assert_eq!(
            run(&files, "python3 main.py a -2", &AtomicBool::new(false)).unwrap(),
            (true, "42 ['a', '-2']  \n".into())
        );
        assert!(available());
        assert!(
            jailed(r"import os; os.write(1, b'\xff')")
                .unwrap_err()
                .to_string()
                .contains("UTF-8")
        );
        let (ok, msg) = jailed("raise ValueError('bad input')").unwrap();
        assert!(!ok && msg.contains("ValueError: bad input"), "{msg}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires real Bubblewrap, user namespaces and distro CPython"]
    fn real_isolation() {
        let code = r#"
import fcntl, os, socket, sys
assert os.getpid() == 2 and os.getcwd() == '/work'
assert set(os.environ) <= {'PWD', 'LC_CTYPE'}, os.environ.keys()
assert set(os.listdir('/')) <= {'usr', 'lib', 'lib64', 'work'}
assert os.listdir('/usr/bin') == ['python3']
assert sys.stdin.read() == ''
for fd in range(3, 4096):
    try: os.fstat(fd)
    except OSError: continue
    raise AssertionError(fd)
def denied(f):
    try: f()
    except OSError: return
    raise AssertionError(f)
for p in ['/proc/self/environ', '/etc/passwd', '/bin/sh', '/dev/null', '/run', '/home']:
    denied(lambda: os.stat(p))
for p in ['/work/main.py', '/work/new', '/usr/bin/new', '/new']:
    denied(lambda: open(p, 'w'))
for af in [socket.AF_INET, socket.AF_INET6, socket.AF_UNIX]:
    denied(lambda: socket.socket(af))
denied(os.fork)
denied(os.setsid)
denied(lambda: fcntl.fcntl(1, fcntl.F_DUPFD, 3))
denied(lambda: os.execv('/bin/sh', ['sh']))
try: bytearray(256 * 1024 * 1024)
except MemoryError: pass
else: raise AssertionError('no memory limit')
print('sealed')
"#;
        assert_eq!(jailed(code).unwrap(), (true, "sealed\n".into()));
    }

    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    #[test]
    #[ignore = "requires real Bubblewrap, user namespaces and distro CPython"]
    fn real_startup_gate() {
        use std::io::Write;
        let mut files = scripts("print('unexpected execution')");
        files.insert("os.py".into(), "print('unexpected import')".into());
        for reply in [b"".as_slice(), b"0"] {
            let mut child = linux::command(&files, &["main.py"])
                .unwrap()
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(reply).unwrap();
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.code(), Some(125));
            assert_eq!(output.stdout, [0]);
            assert!(output.stderr.is_empty());
        }
        assert_eq!(
            jailed(r"import os; os.write(1, b'\0' * 16384)").unwrap(),
            (true, "\0".repeat(16384))
        );
    }

    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    #[test]
    #[ignore = "requires real Bubblewrap, user namespaces and distro CPython"]
    fn real_parent_exit() {
        use std::{
            fs,
            io::Read,
            os::unix::process::{CommandExt, ExitStatusExt},
            process::{Command, Stdio},
            thread,
            time::{Duration, Instant},
        };

        // Run the actual sandbox in a disposable app process. EOF on its
        // control pipe lets it exit normally with the worker still running.
        const CHILD: &str = "AGENTVILLE_TEST_SANDBOX_PARENT";
        if let Ok(phase) = std::env::var(CHILD) {
            thread::spawn(move || {
                let body = "import time; time.sleep(5)";
                if phase == "startup" {
                    // Hold the actual launcher between fork and exec until
                    // reparented. Neither bwrap process can have armed its
                    // death signal yet. No dependence on sub-ms timing.
                    let mut cmd = linux::command(&scripts(body), &["main.py"]).unwrap();
                    let app = std::process::id() as libc::pid_t;
                    // SAFETY: only async-signal-safe operations after fork.
                    unsafe {
                        cmd.pre_exec(move || {
                            while libc::getppid() == app {
                                libc::sched_yield();
                            }
                            Ok(())
                        });
                    }
                    let _ = cmd.status();
                } else {
                    let _ = jailed(body);
                }
                std::process::exit(1); // Check ended before the parent exited.
            });
            assert_eq!(std::io::stdin().read(&mut [0]).unwrap(), 0);
            return;
        }

        // Inspect only this test's descendants from the host. For the late
        // exit case wait for the real script, not the blocked bootstrap.
        fn ready_tree(pid: u32, phase: &str) -> Option<Vec<u32>> {
            let mut tree = Vec::new();
            let mut current = pid;
            loop {
                let tasks = fs::read_dir(format!("/proc/{current}/task")).ok()?;
                current = tasks.flatten().find_map(|task| {
                    fs::read_to_string(task.path().join("children"))
                        .ok()?
                        .split_whitespace()
                        .next()?
                        .parse()
                        .ok()
                })?;
                tree.push(current);
                if phase == "startup" {
                    return Some(tree);
                }
                let stat = fs::read_to_string(format!("/proc/{current}/stat")).ok()?;
                if stat.contains("(python3) S ")
                    && fs::read(format!("/proc/{current}/cmdline"))
                        .ok()?
                        .starts_with(b"/usr/bin/python3\0-E\0-S\0-B\0main.py\0")
                {
                    return Some(tree);
                }
            }
        }

        for (phase, crash) in [
            ("startup", true),
            ("startup", false),
            ("running", true),
            ("running", false),
        ] {
            let mut app = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "sandbox::tests::real_parent_exit"])
                .env(CHILD, phase)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(1);
            let tree = loop {
                if let Some(tree) = ready_tree(app.id(), phase) {
                    break tree;
                }
                assert!(app.try_wait().unwrap().is_none(), "sandbox exited early");
                assert!(Instant::now() < deadline, "never reached {phase}");
                thread::sleep(Duration::from_millis(5));
            };
            if crash {
                app.kill().unwrap();
                assert_eq!(app.wait().unwrap().signal(), Some(libc::SIGKILL));
            } else {
                drop(app.stdin.take());
                assert!(app.wait().unwrap().success());
            }
            let deadline = Instant::now() + Duration::from_secs(1);
            for pid in tree {
                loop {
                    match fs::read_to_string(format!("/proc/{pid}/stat")) {
                        Ok(stat) if stat.contains(") Z ") => break, // Awaiting host reaping.
                        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ESRCH)) => {
                            break;
                        }
                        Err(e) => panic!("cannot inspect PID {pid}: {e}"),
                        Ok(_) => {}
                    }
                    assert!(
                        Instant::now() < deadline,
                        "surviving PID {pid}, phase={phase}, crash={crash}"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires real Bubblewrap, user namespaces and distro CPython"]
    fn real_limits_and_cancellation() {
        use std::time::{Duration, Instant};
        assert!(available());
        for fd in [1, 2] {
            let msg =
                jailed(&format!("import os\nwhile True: os.write({fd}, b'x'*4096)")).unwrap_err();
            assert!(msg.to_string().contains("output limit"));
        }
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                cancel.store(true, Ordering::Release);
            });
            let error = run(
                &scripts("import time; time.sleep(20)"),
                "python3 main.py",
                &cancel,
            )
            .unwrap_err();
            assert!(error.to_string().contains("cancelled"));
        });
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(
            jailed("import time; time.sleep(20)")
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
        assert!(!jailed("while True: pass").unwrap().0);
    }
}
