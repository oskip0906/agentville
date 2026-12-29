#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod coding_repo;
mod collaboration;
mod companion;
mod desktop_cli;
mod engine;
pub mod memory;
pub(crate) mod portable;
pub mod runtime;
mod sandbox;
mod standalone;
mod store;
mod team;
#[cfg(test)]
mod tests;
mod town;
mod ui;
mod workflow;

mod project_runner;

use anyhow::{Context, Result};
use companion::Companion;
use eframe::egui;
use engine::{Engine, Job, now, rows, s};
use serde_json::Value;
use std::{
    env,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use store::Store;

fn home() -> Result<PathBuf> {
    fn path(key: &str) -> Option<PathBuf> {
        env::var_os(key)
            .filter(|x| !x.is_empty())
            .map(PathBuf::from)
    }
    if let Some(dir) = path("AGENTVILLE_HOME") {
        return Ok(dir);
    }
    if let Some(dir) = path("XDG_DATA_HOME") {
        return Ok(dir.join("agentville"));
    }
    #[cfg(windows)]
    let base = path("LOCALAPPDATA");
    #[cfg(target_os = "macos")]
    let base = path("HOME").map(|dir| {
        let old = dir.join(".local/share");
        if old.join("agentville/town.sqlite").exists() {
            old
        } else {
            dir.join("Library/Application Support")
        }
    });
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = path("HOME").map(|dir| dir.join(".local/share"));
    Ok(base
        .context("Set AGENTVILLE_HOME to a private data directory.")?
        .join("agentville"))
}

enum Message {
    Command(Value),
    Reply(Job, Result<Value>),
    Discovery(String, bool),
    Close,
}
struct Update {
    state: Option<Value>,
    command: String,
    error: Option<String>,
    discovering: bool,
}
struct Backend {
    tx: Sender<Message>,
    rx: Receiver<Update>,
    closed: Option<Receiver<()>>,
}
impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Close);
        if let Some(closed) = &self.closed {
            // Give the cancelled check time to remove its container, even on Quit.
            let _ = closed.recv_timeout(Duration::from_secs(6));
        }
    }
}
impl Backend {
    fn start(ctx: egui::Context, client: Companion) -> Self {
        let (tx, commands) = mpsc::channel();
        let send = tx.clone();
        let (updates, rx) = mpsc::channel();
        let (finished, closed) = mpsc::channel();
        thread::spawn(move || {
            let mut checks = Vec::<thread::JoinHandle<()>>::new();
            let mut discovering = false;
            let mut current = String::new();
            let publish = |state: Result<Value>,
                           command: String,
                           error: Option<String>,
                           discovering: bool| {
                let (state, error) = match state {
                    Ok(v) => (Some(v), error),
                    Err(e) => (None, Some(e.to_string())),
                };
                let _ = updates.send(Update {
                    state,
                    command,
                    error,
                    discovering,
                });
                ctx.request_repaint();
            };
            let mut engine = match home()
                .and_then(|dir| Store::open(&dir))
                .and_then(|store| Engine::open(store, client))
            {
                Ok(e) => e,
                Err(e) => {
                    publish(Err(e), String::new(), None, false);
                    return;
                }
            };
            let mut tick = Instant::now();
            loop {
                let mut command = String::new();
                let result: Result<Vec<Job>> = match commands
                    .recv_timeout(tick.saturating_duration_since(Instant::now()))
                {
                    Ok(Message::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        tick = Instant::now() + Duration::from_secs(1);
                        engine.tick(now())
                    }
                    Ok(Message::Command(c)) => {
                        command = s(&c, "commandId").into();
                        match s(&c, "type") {
                            "switch" => {
                                current = s(&c, "project").into();
                                Ok(vec![])
                            }
                            "connect" | "searchModels" if discovering => {
                                Err(anyhow::anyhow!("Discovery already in progress."))
                            }
                            "connect" | "searchModels" => {
                                discovering = true;
                                let mut client = engine.client.clone();
                                let id = std::mem::take(&mut command);
                                let reply = send.clone();
                                thread::spawn(move || {
                                    let result = if c["type"] == "connect" {
                                        client.discover()
                                    } else {
                                        client.search(s(&c, "query"))
                                    };
                                    let _ = reply.send(Message::Discovery(id, result.is_ok()));
                                });
                                Ok(vec![])
                            }
                            _ => engine.action(&c).map(|(id, jobs)| {
                                if c["type"] == "createProject" && c["project"] == current {
                                    current = id;
                                }
                                jobs
                            }),
                        }
                    }
                    Ok(Message::Discovery(id, ok)) => {
                        command = id;
                        discovering = false;
                        if ok {
                            Ok(vec![])
                        } else {
                            Err(anyhow::anyhow!(
                                "T3 discovery failed. Check access, search text and registered folders."
                            ))
                        }
                    }
                    Ok(Message::Reply(job, result)) => engine.reply(job, result),
                };
                let error = match result {
                    Ok(jobs) => {
                        for job in jobs {
                            let reply = send.clone();
                            let client = engine.client.clone();
                            let checking = matches!(job.effect, engine::Effect::Verify(_));
                            let handle = thread::spawn(move || {
                                let result = job.execute(&client);
                                let _ = reply.send(Message::Reply(job, result));
                            });
                            if checking {
                                checks.retain(|job| !job.is_finished());
                                checks.push(handle);
                            }
                        }
                        None
                    }
                    Err(e) => Some(e.to_string()),
                };
                let state = engine.state(&current);
                if let Ok(v) = &state {
                    current = s(&v["project"], "id").to_owned();
                }
                publish(state, command, error, discovering);
            }
            drop(engine); // Cancel in-flight checks before joining their cleanup.
            for check in checks {
                let _ = check.join();
            }
            let _ = finished.send(());
        });
        Self {
            tx,
            rx,
            closed: Some(closed),
        }
    }
}

fn main() -> Result<()> {
    let mut roots: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    if roots.first().is_some_and(|p| p.as_os_str() == "--version") {
        println!("AgentVille {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let probe = roots.first().is_some_and(|p| p.as_os_str() == "--probe");
    if probe {
        roots.remove(0);
    }
    if roots.is_empty() {
        roots.push(PathBuf::from("."));
    }
    let mut client = Companion::new(roots)?;
    if probe {
        client.discover().map_err(|_| {
            anyhow::anyhow!(
                "Discovery failed. Check the local T3 installation and registered folders."
            )
        })?;
        println!(
            "Matching T3 projects: {}",
            rows(&client.connection(""), "projects").len()
        );
        return Ok(());
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1260., 830.])
            .with_min_inner_size([900., 590.])
            .with_drag_and_drop(true)
            .with_icon(ui::icon()),
        #[cfg(all(target_os = "linux", feature = "town3d"))]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            if ui::scene::prefer_x11() {
                builder.with_x11();
            }
        })),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "AgentVille",
        opts,
        Box::new(move |cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, client)))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
