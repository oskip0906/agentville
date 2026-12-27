//! Offline project checks. Every invocation gets a new input tree and scratch space.
use crate::coding_repo::project::Assets;
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

type Map = BTreeMap<String, String>;
pub(crate) mod docker;

#[cfg(all(
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;

#[cfg(not(all(
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
mod linux {
    use super::*;
    pub(crate) fn check_folders(_: &str) -> Result<()> {
        Ok(())
    }

    pub(crate) fn suggestions(
        _: &std::path::Path,
        _: Option<&std::path::Path>,
        _: &Map,
        _: &str,
        _: &str,
        _: &[String],
    ) -> Vec<String> {
        Vec::new()
    }
}
pub(crate) use linux::{check_folders, suggestions};

// Never quote a command line, host path or arbitrary tool output in a blocker.
pub(crate) fn identifier(value: &str) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-/+".contains(&b))
        && !value.starts_with(['/', '.'])
        && !crate::coding_repo::project::secret(value)
        && crate::memory::check_credentials(value).is_ok())
    .then_some(value)
}

pub(crate) fn destination(dest: &str) -> &str {
    match dest {
        "@rustup" => "stable Rust",
        "@cargo" => "the public Cargo registry",
        "@tools" => "custom tools (@tools)",
        _ => identifier(dest)
            .or_else(|| (dest == ".venv").then_some(dest))
            .unwrap_or("the selected mapping"),
    }
}

pub(crate) fn parse(command: &str) -> Result<Vec<Vec<String>>> {
    ensure!(command.len() <= 8192, "Check commands exceed 8192 bytes.");
    let mut commands = Vec::new();
    for line in command.lines().map(str::trim).filter(|s| !s.is_empty()) {
        ensure!(commands.len() < 32, "Use at most 32 check commands.");
        let mut args = Vec::new();
        let mut word = String::new();
        let mut started = false;
        let mut quote = None;
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            ensure!(!c.is_control() || c == '\t', "Invalid command character.");
            if Some(c) == quote {
                quote = None;
            } else if c == '\\' && quote != Some('\'') {
                let Some(next) = chars.next() else {
                    anyhow::bail!("Incomplete escape in check command.")
                };
                ensure!(!next.is_control(), "Invalid command escape.");
                word.push(next);
            } else if quote.is_some() {
                word.push(c);
            } else if matches!(c, '\'' | '"') {
                quote = Some(c);
            } else if c.is_whitespace() {
                if started {
                    args.push(std::mem::take(&mut word));
                }
                started = false;
                continue;
            } else {
                ensure!(
                    !"|&;<>\x60".contains(c),
                    "Use one command per line without shell operators."
                );
                word.push(c);
            }
            started = true;
        }
        ensure!(quote.is_none(), "Unclosed quote in check command.");
        if started {
            args.push(word);
        }
        ensure!(
            args.first()
                .is_some_and(|s| !s.is_empty() && !s.starts_with('-')),
            "Expected a check executable."
        );
        commands.push(args);
    }
    ensure!(!commands.is_empty(), "Enter a check command.");
    Ok(commands)
}

pub fn validate(command: &str) -> Result<()> {
    parse(command).map(drop)
}

pub fn available() -> Result<()> {
    let (code, _) = run(
        &Map::new(),
        "/usr/bin/python3 -I -S -c pass",
        "",
        &AtomicBool::new(false),
    )?;
    ensure!(code == 0, "The isolated check probe failed.");
    Ok(())
}

struct Budget<'a> {
    cancel: &'a AtomicBool,
    deadline: Instant,
}

impl Budget<'_> {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Acquire),
            "Project check cancelled."
        );
        ensure!(Instant::now() < self.deadline, "Project check timed out.");
        Ok(())
    }
}

fn relative(path: &str) -> bool {
    path.len() <= 4096
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|p| !matches!(p, "" | "." | "..") && p.len() <= 255)
}

pub fn run(files: &Map, command: &str, deps: &str, cancel: &AtomicBool) -> Result<(i32, String)> {
    run_with_assets(files, &Assets::default(), command, deps, cancel)
}

pub fn run_with_assets(
    files: &Map,
    assets: &Assets,
    command: &str,
    deps: &str,
    cancel: &AtomicBool,
) -> Result<(i32, String)> {
    let budget = Budget {
        cancel,
        deadline: Instant::now() + Duration::from_secs(120),
    };
    budget.check()?;
    let commands = parse(command)?;
    ensure!(
        files.len() <= 2000
            && files
                .iter()
                .all(|(p, s)| relative(p) && s.len() <= 256 * 1024)
            && files.values().map(String::len).sum::<usize>() <= 8 * 1024 * 1024,
        "Invalid project path or project exceeds the check limits (2000 files, 256 KiB each, 8 MiB total)."
    );
    assets.validate(files)?;
    ensure!(deps.len() <= 16384, "Dependency list is too large.");
    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    return linux::execute(files, assets, &commands, deps, &budget);
    #[cfg(not(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    {
        let _ = commands;
        anyhow::bail!("Project isolation requires 64-bit GNU/Linux on x86_64 or aarch64.")
    }
}

#[cfg(test)]
mod tests;
