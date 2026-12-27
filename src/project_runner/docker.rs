//! One private Linux container per command, including the empty save-time probe.
//! Only the importer can write /work. Neither user receives host mounts.
mod process;
#[cfg(test)]
pub(crate) mod tests;

use super::*;
use anyhow::{Context, bail};
use process::Client;
use serde_json::{Value, json};
use std::{
    env,
    fs::File,
    io::{Seek, Write},
    path::PathBuf,
    process::Stdio,
};
use uuid::Uuid;

const DAEMON: &str = "Cannot reach local Docker. Start Docker Desktop in Linux container mode or start the local Linux engine and check socket access.";
const IMAGE: &str = "Local Linux image unavailable or declares volumes. Install a trusted Linux image with Python 3 and your check tools, then save again. AgentVille never pulls images.";
const NETWORK: &str = "Docker network isolation could not be verified. Check network mode none, interface state and IPv4 and IPv6 routes inside the container.";
const ISOLATION: &str = "Docker isolation failed. Use a Linux image with python3 on PATH and enable seccomp and cgroup v2 CPU, memory, swap and process limits.";
const LOST: &str = "Docker did not confirm a complete check. Verify Docker is running and retry.";
const LIMIT: usize = 256 * 1024;
const CHECK: &str = concat!(
    include_str!("docker/network.py"),
    "\n",
    include_str!("docker/check.py")
);
const IMPORT: &str = include_str!("docker/import.py");

fn local_host() -> Result<String> {
    #[cfg(windows)]
    let host = "npipe:////./pipe/dockerDesktopLinuxEngine".to_string();
    #[cfg(unix)]
    let host = {
        let desktop = env::home_dir().map(|home| {
            home.join(if cfg!(target_os = "macos") {
                ".docker/run/docker.sock"
            } else {
                ".docker/desktop/docker.sock"
            })
        });
        let path = desktop
            .filter(|p| p.is_absolute() && p.exists())
            .unwrap_or_else(|| PathBuf::from("/var/run/docker.sock"));
        format!("unix://{}", path.to_str().context(DAEMON)?)
    };
    ensure!(
        env::var_os("DOCKER_HOST").is_none_or(|v| v.is_empty() || v == host.as_str()),
        "Only the local Docker socket is supported. Clear DOCKER_HOST and restart AgentVille."
    );
    Ok(host)
}

fn client() -> Result<Client> {
    #[cfg(all(test, target_os = "linux"))]
    if let Some(cli) = tests::stub() {
        return cli;
    }
    Ok(Client {
        exe: crate::desktop_cli::locate("docker").context("Install Docker Desktop with its Docker CLI or Docker Engine on Linux. Restart AgentVille after installation.")?,
        host: local_host()?,
        config: tempfile::tempdir().context("Cannot create private Docker configuration. Check temporary storage.")?,
    })
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.strip_prefix("sha256:")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(crate) fn validate_image(name: &str) -> Result<()> {
    ensure!(
        name.len() <= 255
            && name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b":/._-".contains(&c))
            && !name.contains("..")
            && !name.contains("//"),
        "Enter a trusted local Docker image name and tag, such as python:3.13-slim."
    );
    crate::memory::check_credentials(name)
}

fn inspect(cli: &Client, name: &str, budget: &Budget) -> Result<String> {
    validate_image(name)?;
    let os = cli.query(&["version", "--format", "{{.Server.Os}}"], budget, DAEMON)?;
    ensure!(
        os == "linux",
        "Switch Docker Desktop to Linux containers and save again."
    );
    let line = cli.query(
        &[
            "image",
            "inspect",
            "--format",
            r#"{{.Id}} {{.Os}} {{if index .Config "Volumes"}}volumes{{else}}plain{{end}}"#,
            name,
        ],
        budget,
        IMAGE,
    )?;
    let id = line
        .strip_suffix(" linux plain")
        .filter(|id| valid_id(id))
        .context(IMAGE)?;
    Ok(id.to_owned())
}

pub(crate) fn probe(name: &str, expected: Option<&str>, checks: &str) -> Result<String> {
    let budget = Budget {
        cancel: &AtomicBool::new(false),
        deadline: Instant::now() + Duration::from_secs(20),
    };
    let cli = client()?;
    let id = inspect(&cli, name, &budget)?;
    ensure!(
        expected.is_none_or(|old| old == id),
        "Docker image changed. Save the brief and review the new image ID."
    );
    let tools = parse(checks)?
        .into_iter()
        .map(|args| args[0].clone())
        .collect::<Vec<_>>();
    let (code, _) = container(&cli, &id, None, &tools, &budget)?;
    ensure!(code == 0, ISOLATION);
    Ok(id)
}

pub(crate) fn run(
    files: &Map,
    assets: &Assets,
    command: &str,
    id: &str,
    cancel: &AtomicBool,
) -> Result<(i32, String)> {
    let budget = Budget {
        cancel,
        deadline: Instant::now() + Duration::from_secs(120),
    };
    budget.check()?;
    let commands = parse(command)?;
    ensure!(commands.len() == 1, "Run one isolated check at a time.");
    let cli = client()?;
    ensure!(valid_id(id) && inspect(&cli, id, &budget)? == id, IMAGE);
    let mut snapshot = tempfile::tempfile_in(cli.config.path())
        .context("Cannot stage Docker input. Check temporary storage.")?;
    assets.write_snapshot(files, &mut snapshot, || budget.check())?;
    snapshot.rewind()?;
    container(&cli, id, Some(snapshot), &commands[0], &budget)
}

fn container(
    cli: &Client,
    id: &str,
    snapshot: Option<File>,
    args: &[String],
    budget: &Budget,
) -> Result<(i32, String)> {
    budget.check()?;
    ensure!(valid_id(id), IMAGE);
    let name = format!("agentville-{}", Uuid::new_v4().simple());
    let result = (|| {
        let cid = cli.query(
            &[
                "create",
                "--name",
                &name,
                "--pull=never",
                "--interactive",
                "--network=none",
                "--read-only",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges",
                "--user=65534:65534",
                "--cgroupns=private",
                "--ipc=private",
                "--no-healthcheck",
                "--pids-limit=128",
                "--memory=1g",
                "--memory-swap=1g",
                "--cpus=2",
                "--ulimit=nofile=1024:1024",
                "--ulimit=core=0:0",
                "--ulimit=fsize=268435456:268435456",
                "--log-driver=none",
                "--workdir=/",
                "--tmpfs",
                "/tmp:rw,exec,nosuid,nodev,size=768m,mode=1777",
                "--tmpfs",
                "/work:rw,exec,nosuid,nodev,size=288m,uid=65533,gid=65533,mode=0755",
                "--entrypoint",
                "python3",
                id,
                "-I",
                "-S",
                "-B",
                "-c",
                CHECK,
            ],
            budget,
            ISOLATION,
        )?;
        ensure!(
            cid.len() == 64 && cid.bytes().all(|b| b.is_ascii_hexdigit()),
            ISOLATION
        );
        let network = cli.query(
            &[
                "container",
                "inspect",
                "--format",
                "{{.HostConfig.NetworkMode}}",
                &cid,
            ],
            budget,
            NETWORK,
        )?;
        ensure!(network == "none", NETWORK);
        budget.check()?;
        let mut gate = cli.launch(&["start", "-ai", &cid], Stdio::piped(), LIMIT + 1)?;
        gate.ready(budget)?;
        let (snapshot, request) = if let Some(snapshot) = snapshot {
            (snapshot, json!(args))
        } else {
            // Exercise the complete import path before any paid turn, without
            // passing project files or executing the proposed commands.
            let mut empty = tempfile::tempfile_in(cli.config.path())?;
            empty.write_all(b"[]\n")?;
            empty.rewind()?;
            (empty, json!({"tools":args}))
        };
        let (code, ack) = cli
            .launch(
                &[
                    "exec",
                    "-i",
                    "--user=65533:65533",
                    &cid,
                    "python3",
                    "-I",
                    "-S",
                    "-B",
                    "-c",
                    IMPORT,
                ],
                snapshot.into(),
                2,
            )?
            .finish(budget, 2)?;
        ensure!(
            code == 0 && ack == b"OK",
            "Could not import the complete Git snapshot into Docker. Check temporary space and image permissions."
        );
        budget.check()?;
        gate.release(format!("{request}\n").into_bytes())?;
        let (code, mut output) = gate.finish(budget, LIMIT + 1)?;
        // Independent daemon evidence distinguishes a real nonzero exit from
        // startup errors, a lost attach, a killed container or an OOM.
        let state = cli.query(
            &["container", "inspect", "--format", "{{json .State}}", &cid],
            budget,
            LOST,
        )?;
        let state: Value = serde_json::from_str(&state).context(LOST)?;
        ensure!(
            state["Status"] == "exited"
                && state["ExitCode"] == code
                && state["Error"] == ""
                && state["OOMKilled"] == false,
            LOST
        );
        match output.pop() {
            Some(b'D') => Ok((code, String::from_utf8_lossy(&output).into_owned())),
            Some(n @ 1..=32) if request.is_object() => bail!(
                "Missing executable for check {n}. Choose a local image with that tool on PATH and save again."
            ),
            Some(b'M') => bail!(
                "Cannot start the check. Verify the executable, Git execute bit and interpreter in the selected Docker image."
            ),
            _ => bail!(LOST),
        }
    })();
    // The name is known even if creation timed out before returning its ID.
    // Stop and expiry must never cancel the removal itself.
    let cleanup = Budget {
        cancel: &AtomicBool::new(false),
        deadline: Instant::now() + Duration::from_secs(5),
    };
    if cli
        .query(&["rm", "--force", "--volumes", &name], &cleanup, LOST)
        .as_deref()
        .ok()
        != Some(name.as_str())
    {
        let reason = result.err().map_or_else(String::new, |e| format!("{e} "));
        bail!(
            "{reason}Docker cleanup unconfirmed. Check Docker Desktop for {name} and remove it before retrying."
        );
    }
    budget.check()?;
    result
}
