//! One explicitly authorized, ephemeral Codex app-server turn. The host owns
//! its sign-in. AgentVille never opens its credential store or asks for tokens.
use super::{DEADLINE, REQUEST_LIMIT, TEXT_LIMIT, bounded_json, check_cancel};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

mod protocol;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::fixture_record;

pub const MODEL: &str = "gpt-6-luna";
const PROVIDER: &str = "agentville";
const VERSION: &str = "0.180.0";
const INVALID_BOARD: &str =
    "Assignment rejected · supply one task per owner and select an owner ID as integrator.";
const INVALID: &str = "Codex did not confirm an isolated text-only turn.";
const CONFIG: &str = "Signed-in Codex requires a compatible configuration without overrides, hooks, or managed policy.";
const INSTALL: &str = "Install Codex CLI 0.180.0 on PATH.";
const ACCOUNT: &str = "An existing Codex ChatGPT sign-in is required.";
const BACKEND: &str = "Expected a signed-in ChatGPT account on the default backend.";
const TIMEOUT: &str = "Codex turn timed out.";
const START: &str = "Cannot launch Codex CLI 0.180.0.";
const VERSION_ERROR: &str = "Expected Codex CLI 0.180.0.";

// Never forward subprocess diagnostics, configuration values, paths, or RPC errors.
pub fn failure(error: &anyhow::Error) -> &'static str {
    let message = error.to_string();
    [
        INSTALL,
        ACCOUNT,
        BACKEND,
        TIMEOUT,
        START,
        VERSION_ERROR,
        CONFIG,
        INVALID,
        INVALID_BOARD,
        "Turn exceeds size limit.",
    ]
    .into_iter()
    .find(|label| message == *label)
    .unwrap_or("Signed-in Codex failed · check the CLI and session. No automatic retry.")
}

const DISABLED: &[&str] = &[
    "apps",
    "auth_elicitation",
    "hooks",
    "memories",
    "multi_agent",
    "plugins",
    "remote_control",
    "search_tool",
    "shell_snapshot",
    "shell_tool",
];

struct Host {
    executable: PathBuf,
    home: PathBuf,
}

impl Host {
    fn locate() -> Result<Self> {
        let home = match env::var_os("CODEX_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => env::home_dir().context(CONFIG)?.join(".codex"),
        };
        ensure!(home.is_absolute(), CONFIG);
        let executable = env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(format!("codex{}", env::consts::EXE_SUFFIX)))
            .find(|path| path.is_file())
            .context(INSTALL)?;
        Ok(Self {
            executable,
            home: home.canonicalize().context(ACCOUNT)?,
        })
    }

    fn command(&self, cwd: &Path) -> Result<Command> {
        check_home(&self.home)?;
        #[cfg(unix)]
        let system = PathBuf::from("/etc/codex");
        #[cfg(windows)]
        let system =
            PathBuf::from(env::var_os("ProgramData").context(CONFIG)?).join("OpenAI/Codex");
        for name in ["config.toml", "managed_config.toml", "requirements.toml"] {
            absent(&system.join(name))?;
        }
        self.isolated_command(cwd)
    }

    fn isolated_command(&self, cwd: &Path) -> Result<Command> {
        let mut cmd = Command::new(&self.executable);
        cmd.current_dir(cwd)
            .env_clear()
            .env("CODEX_HOME", &self.home)
            .env("CODEX_SQLITE_HOME", cwd)
            .env("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED", "1")
            .env("HOME", cwd)
            .env("RUST_LOG", "off")
            .args(["app-server", "--stdio", "--strict-config", "--log-dir"])
            .arg(cwd);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.env("PATH", "/usr/bin:/bin").process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000).env("USERPROFILE", cwd);
            for key in ["SystemRoot", "ProgramData"] {
                cmd.env(key, env::var_os(key).context(CONFIG)?);
            }
        }
        for option in [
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
            "analytics.enabled=false",
            "check_for_update_on_startup=false",
        ] {
            cmd.args(["-c", option]);
        }
        cmd.arg("-c").arg(format!("model=\"{MODEL}\""));
        for feature in DISABLED {
            cmd.arg("-c").arg(format!("features.{feature}=false"));
        }
        Ok(cmd)
    }
}

fn absent(path: &Path) -> Result<()> {
    ensure!(
        matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        CONFIG
    );
    Ok(())
}

// app-server loads .env before parsing arguments and lacks exec's ignore-user-config.
// Reject custom providers, auth commands, managed redirects etc. before launching.
// Never echo config values or parser errors. Only inert CLI preferences are allowed.
fn check_home(home: &Path) -> Result<()> {
    for file in [
        ".env",
        "hooks.json",
        "managed_config.toml",
        "requirements.toml",
    ] {
        absent(&home.join(file))?;
    }
    let path = home.join("config.toml");
    let meta = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => result.context(CONFIG)?,
    };
    ensure!(meta.is_file() && meta.len() <= 256 * 1024, CONFIG);
    let mut text = String::new();
    fs::File::open(path)
        .context(CONFIG)?
        .take(256 * 1024 + 1)
        .read_to_string(&mut text)
        .context(CONFIG)?;
    ensure!(text.len() <= 256 * 1024, CONFIG);
    let doc = toml_edit::Document::parse(text).map_err(|_| anyhow::anyhow!(CONFIG))?;
    for (key, item) in doc.iter() {
        ensure!(
            match key {
                "model"
                | "model_reasoning_effort"
                | "model_reasoning_summary"
                | "model_verbosity"
                | "personality"
                | "approval_policy"
                | "sandbox_mode"
                | "web_search"
                | "check_for_update_on_startup"
                | "hide_agent_reasoning"
                | "tui"
                | "notice"
                | "projects" => true,
                "cli_auth_credentials_store" => item.as_str() == Some("file"),
                _ => false,
            },
            CONFIG
        );
    }
    Ok(())
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: this child leads its own group and hasn't yet been reaped.
        unsafe {
            libc::kill(-(self.0.id() as i32), libc::SIGKILL);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn workspace() -> Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("agentville-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir()?)
}

pub(super) fn invoke(request: &Value, cancel: &Arc<AtomicBool>) -> Result<Value> {
    check_cancel(cancel)?;
    ensure!(
        request["mode"] == "chatgpt"
            && request["model"] == MODEL
            && request.get("script").is_none(),
        INVALID
    );
    bounded_json(request, REQUEST_LIMIT)?;
    ensure!(!cfg!(test), "Tests require a synthetic app-server.");
    let cwd = workspace()?;
    let dir = cwd.path().canonicalize()?;
    let host = Host::locate()?;
    let cmd = host.command(&dir)?;
    run(cmd, host.home, dir, request, cancel, DEADLINE)
}

fn run(
    mut cmd: Command,
    home: PathBuf,
    cwd: PathBuf,
    request: &Value,
    cancel: &Arc<AtomicBool>,
    limit: Duration,
) -> Result<Value> {
    let start = Instant::now();
    check_cancel(cancel)?;
    let mut server = Server(
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context(START)?,
    );
    let mut stdin = server.0.stdin.take().context(INVALID)?;
    let stdout = server.0.stdout.take().context(INVALID)?;
    let stop = Arc::clone(cancel);
    let request = request.clone();
    let (tx, rx) = mpsc::channel();
    // Keep blocking reads and writes off the control loop. Check again just
    // before writing, since cancellation can arrive during the handshake.
    thread::Builder::new().spawn(move || {
        let mut reader = BufReader::new(stdout.take(2 * 1024 * 1024));
        let mut rpc = Rpc {
            routing_ready: false,
            stdin: &mut stdin,
            reader: &mut reader,
            authorize: &|| {
                check_cancel(&stop)?;
                ensure!(start.elapsed() < limit, TIMEOUT);
                Ok(())
            },
        };
        let _ = tx.send(rpc.exchange(&home, &cwd, &request));
    })?;
    loop {
        check_cancel(cancel)?;
        let left = limit.checked_sub(start.elapsed()).context(TIMEOUT)?;
        match rx.recv_timeout(left.min(Duration::from_millis(25))) {
            Ok(result) => {
                check_cancel(cancel)?;
                ensure!(start.elapsed() < limit, TIMEOUT);
                return result;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => bail!(INVALID),
        }
    }
}

struct Rpc<'a> {
    routing_ready: bool,
    stdin: &'a mut dyn Write,
    reader: &'a mut dyn BufRead,
    authorize: &'a dyn Fn() -> Result<()>,
}

impl Rpc<'_> {
    fn send(&mut self, request: Value) -> Result<()> {
        let mut line = bounded_json(&request, 2 * REQUEST_LIMIT + 4096)?;
        line.push(b'\n');
        (self.authorize)()?;
        self.stdin.write_all(&line).context(INVALID)?;
        self.stdin.flush().context(INVALID)
    }

    fn read(&mut self) -> Result<Value> {
        let mut line = Vec::new();
        self.reader
            .take(512 * 1024)
            .read_until(b'\n', &mut line)
            .context(INVALID)?;
        ensure!(line.last() == Some(&b'\n'), INVALID);
        let msg: Value = serde_json::from_slice(&line).map_err(|_| anyhow::anyhow!(INVALID))?;
        ensure!(msg.is_object() && msg.get("error").is_none(), INVALID);
        Ok(msg)
    }
}
