//! The CLI is a transport. Never treat a disconnected client as check evidence.
use super::*;
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
};

pub(super) struct Client {
    pub exe: PathBuf,
    pub host: String,
    pub config: tempfile::TempDir,
}

pub(super) struct Process {
    child: Child,
    output: mpsc::Receiver<std::io::Result<Vec<u8>>>,
}

impl Client {
    pub fn launch(&self, args: &[&str], input: Stdio, limit: usize) -> Result<Process> {
        let mut cmd: Command = crate::desktop_cli::isolated(&self.exe, self.config.path());
        let mut child = cmd
            .env("HOME", self.config.path())
            .env("USERPROFILE", self.config.path())
            .arg("--config")
            .arg(self.config.path())
            .arg("--host")
            .arg(&self.host)
            .args(args)
            .stdin(input)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context(DAEMON)?;
        let mut stdout = child.stdout.take().context(DAEMON)?;
        let (tx, output) = mpsc::channel();
        // Bound memory even during a blocked write or an unresponsive daemon.
        let process = Process { child, output };
        let gate = args[0] == "start";
        thread::Builder::new()
            .spawn(move || {
                if gate {
                    let mut ready = [0];
                    let result = stdout.read_exact(&mut ready).map(|()| ready.to_vec());
                    if tx.send(result).is_err() {
                        return;
                    }
                }
                let mut data = Vec::new();
                let result = stdout
                    .take((limit + 1) as u64)
                    .read_to_end(&mut data)
                    .map(|_| data);
                let _ = tx.send(result);
            })
            .context(DAEMON)?;
        Ok(process)
    }

    pub fn query(&self, args: &[&str], budget: &Budget, problem: &'static str) -> Result<String> {
        let (code, data) = self
            .launch(args, Stdio::null(), 8192)?
            .finish(budget, 8192)?;
        ensure!(code == 0, problem);
        Ok(String::from_utf8(data).context(problem)?.trim().to_owned())
    }
}

impl Process {
    fn receive(&self, budget: &Budget) -> Result<Vec<u8>> {
        loop {
            budget.check()?;
            match self.output.recv_timeout(Duration::from_millis(20)) {
                Ok(data) => return data.context(DAEMON),
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(_) => anyhow::bail!(DAEMON),
            }
        }
    }

    pub fn ready(&self, budget: &Budget) -> Result<()> {
        ensure!(
            self.receive(budget).map_err(|e| {
                if budget.check().is_err() {
                    e
                } else {
                    anyhow::anyhow!(ISOLATION)
                }
            })? == b"R",
            ISOLATION
        );
        Ok(())
    }

    pub fn release(&mut self, args: Vec<u8>) -> Result<()> {
        let mut pipe = self.child.stdin.take().context(DAEMON)?;
        thread::Builder::new()
            .spawn(move || {
                // The supervisor requires a complete JSON line before dispatch.
                let _ = pipe.write_all(&args);
            })
            .context(DAEMON)?;
        Ok(())
    }

    pub fn finish(mut self, budget: &Budget, limit: usize) -> Result<(i32, Vec<u8>)> {
        let data = self.receive(budget)?;
        ensure!(
            data.len() <= limit,
            "Project check exceeded the output limit."
        );
        loop {
            budget.check()?;
            if let Some(status) = self.child.try_wait().context(DAEMON)? {
                return Ok((status.code().context(DAEMON)?, data));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
