//! A single ChatGPT sign-in lives only inside a verified app-server process.
//! Serialize access to its stdio stream. Discard the whole session after an
//! interrupted or invalid exchange so no queued messages cross turns.
use super::{DEADLINE, REQUEST_LIMIT, TEXT_LIMIT, bounded_json, check_cancel, only_fields};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        LazyLock, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

mod helper;
mod protocol;
#[cfg(test)]
mod tests;
mod turn;

const INVALID: &str = "ChatGPT did not confirm an isolated session.";
const SIGN_IN: &str = "Sign in to ChatGPT again.";
const TIMEOUT: &str = "ChatGPT request timed out.";
const POLL: Duration = Duration::from_millis(25);

static SESSION: Mutex<Option<helper::Server>> = Mutex::new(None);
static CONNECTED: AtomicBool = AtomicBool::new(false);

/// Cheap presence check for the UI. Hash the executable on the worker before launch.
pub fn available() -> bool {
    helper::locate().is_ok()
}

pub fn connected() -> bool {
    if let Ok(mut session) = SESSION.try_lock()
        && let Some(server) = session.as_mut()
        && !server.running()
    {
        CONNECTED.store(false, Ordering::Release);
    }
    CONNECTED.load(Ordering::Acquire)
}

struct Request<'a> {
    cancel: &'a AtomicBool,
    deadline: Instant,
}

impl Request<'_> {
    fn check(&self) -> Result<()> {
        check_cancel(self.cancel)?;
        ensure!(Instant::now() < self.deadline, TIMEOUT);
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'static, Option<helper::Server>>> {
        loop {
            self.check()?;
            match SESSION.try_lock() {
                Ok(session) => return Ok(session),
                Err(TryLockError::WouldBlock) => thread::sleep(POLL),
                Err(TryLockError::Poisoned(_)) => bail!(INVALID),
            }
        }
    }
}

// Static values have no Rust destructor at process exit. Release an idle
// helper and its temporary directory on normal shutdown, without waiting for
// another thread's lock. EOF also ends the helper if the parent exits abruptly.
extern "C" fn cleanup() {
    if let Ok(mut session) = SESSION.try_lock() {
        session.take();
    }
}

pub fn connect(notify: impl Fn(String), cancel: &AtomicBool) -> Result<Vec<String>> {
    let req = Request {
        cancel,
        deadline: Instant::now() + Duration::from_secs(300),
    };
    let mut slot = req.lock()?;
    ensure!(
        !slot.as_mut().is_some_and(helper::Server::running),
        "Already signed in to ChatGPT."
    );
    CONNECTED.store(false, Ordering::Release);
    slot.take();
    static CLEANUP: LazyLock<bool> = LazyLock::new(|| {
        // SAFETY: cleanup is a no-argument C callback with static lifetime.
        unsafe { libc::atexit(cleanup) == 0 }
    });
    ensure!(*CLEANUP, INVALID);
    let mut server = helper::Server::start(&req)?;
    let models = Rpc::new(&mut server.wire, &req).login(&server.home, notify)?;
    req.check()?;
    server.models.clone_from(&models);
    *slot = Some(server);
    CONNECTED.store(true, Ordering::Release);
    Ok(models)
}

pub fn disconnect() -> Result<()> {
    let mut slot = SESSION.lock().map_err(|_| anyhow!(INVALID))?;
    CONNECTED.store(false, Ordering::Release);
    if let Some(mut server) = slot.take() {
        let req = Request {
            cancel: &AtomicBool::new(false),
            deadline: Instant::now() + Duration::from_secs(5),
        };
        Rpc::new(&mut server.wire, &req).logout()?;
    }
    Ok(())
}

pub fn complete(
    model: &str,
    instructions: &str,
    input: &str,
    cancel: &AtomicBool,
) -> Result<String> {
    let req = Request {
        cancel,
        deadline: Instant::now() + DEADLINE,
    };
    ensure!(
        instructions.len().saturating_add(input.len()) <= REQUEST_LIMIT,
        "Turn exceeds size limit."
    );
    let mut slot = req.lock()?;
    let server = slot.as_mut().context(SIGN_IN)?;
    ensure!(
        server.models.iter().any(|m| m == model),
        "Select a listed ChatGPT model."
    );
    let result = Rpc::new(&mut server.wire, &req).complete(&server.cwd, model, instructions, input);
    if result.is_err() {
        CONNECTED.store(false, Ordering::Release);
        slot.take();
    }
    result
}

struct Wire {
    outbound: mpsc::SyncSender<Vec<u8>>,
    inbound: mpsc::Receiver<Vec<u8>>,
    serial: u64,
    retired: std::collections::VecDeque<String>,
}

struct Rpc<'a> {
    wire: &'a mut Wire,
    req: &'a Request<'a>,
    remaining: usize,
    logging_in: bool,
}
