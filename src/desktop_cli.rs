//! Resolve trusted native programs before clearing the child's environment.
//! Never search a relative path, invoke a shell shim or use a repository cwd.
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

pub fn locate(name: &str) -> Option<PathBuf> {
    let mut dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    if let Some(home) = env::home_dir() {
        dirs.push(home.join(".local/bin"));
        if name == "docker" {
            dirs.push(home.join(".docker/bin"));
        }
        if name == "codex" {
            dirs.push(home.join(".codex/bin"));
        }
    }
    #[cfg(target_os = "macos")]
    dirs.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/Applications/Docker.app/Contents/Resources/bin",
        ]
        .map(PathBuf::from),
    );
    #[cfg(windows)]
    if let Some(root) = env::var_os("ProgramFiles") {
        let root = PathBuf::from(root);
        match name {
            "git" => dirs.push(root.join("Git/cmd")),
            "docker" => dirs.push(root.join("Docker/Docker/resources/bin")),
            _ => (),
        }
    }
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
}

pub fn isolated(exe: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env_clear().current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        if let Some(root) = env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
        cmd.env("TEMP", cwd).env("TMP", cwd);
    }
    cmd
}
