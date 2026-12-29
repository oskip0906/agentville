//! The engine resolves Git, effective locks and mounts. Keep drafts limited to user inputs.
use super::*;
use std::collections::BTreeSet;

// Keep the desktop responsive (including Stop) while the system picker is open.
pub(in crate::ui) type FolderPicker = std::sync::mpsc::Receiver<Result<Option<String>, ()>>;

fn choose(ui: &mut Ui, c: &mut Value, picker: &mut Option<FolderPicker>) {
    if picker.is_none() && ui.button("Choose folder").clicked() {
        let (tx, rx) = std::sync::mpsc::channel();
        *picker = Some(rx);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let choice = std::process::Command::new("/usr/bin/zenity")
                .args([
                    "--file-selection",
                    "--directory",
                    "--title=Choose a local Git repository",
                ])
                .current_dir("/")
                .output()
                .map_err(|_| ())
                .and_then(|o| match o.status.code() {
                    Some(0) => {
                        let path = String::from_utf8(o.stdout).map_err(|_| ())?;
                        let path = path.strip_suffix('\n').ok_or(())?;
                        if !path.starts_with('/') || path.chars().any(char::is_control) {
                            return Err(());
                        }
                        Ok(Some(path.to_owned()))
                    }
                    Some(1) => Ok(None),
                    _ => Err(()),
                });
            let _ = tx.send(choice);
            ctx.request_repaint();
        });
    }
    if let Some(rx) = picker {
        match rx.try_recv() {
            Ok(Ok(path)) => {
                if let Some(path) = path {
                    c["root"] = json!(path);
                }
                *picker = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => small(ui, "Choosing a folder…"),
            _ => {
                small(
                    ui,
                    "Folder picker unavailable. Install Zenity or paste the absolute path.",
                );
                if ui.button("Dismiss").clicked() {
                    *picker = None;
                }
            }
        }
    }
}

pub(super) fn editor(ui: &mut Ui, c: &mut Value, picker: &mut Option<FolderPicker>) {
    title(ui, "Repository & checks");
    small(
        ui,
        "Up to 2,000 tracked files at HEAD and 256 MiB total. Text up to 256 KiB per file and 8 MiB combined. Binary and larger files stay unchanged.",
    );
    if cfg!(target_os = "linux") {
        choose(ui, c, picker);
    } else if cfg!(windows) {
        small(ui, r"Paste a local path such as C:\Projects\my-app");
    } else {
        small(ui, "Paste a local path such as /Users/me/Projects/my-app");
    }
    field(ui, c, "root", "Local Git repository · absolute path", 1);
    let mut docker = c["runner"] == "docker";
    if SUPPORTED {
        ui.checkbox(&mut docker, "Use local Docker for checks");
    } else {
        docker = true;
    }
    if docker && c["runner"] != "docker" {
        c["runner"] = json!("docker");
        c["image"] = json!("python:3.13-slim");
        c["deps"] = json!("");
        c.as_object_mut().unwrap().remove("exclude");
    } else if !docker && c["runner"] == "docker" {
        let draft = c.as_object_mut().unwrap();
        draft.remove("runner");
        draft.remove("image");
    }
    if docker {
        title(ui, "Local Docker · Linux containers");
        small(
            ui,
            "Start Docker Desktop or a local Linux engine. Install a trusted Linux image with python3 and your tools first. AgentVille never downloads images or mounts host folders.",
        );
        field(ui, c, "image", "Local image · name and tag", 1);
        small(
            ui,
            "For Python, install python:3.13-slim in Docker Desktop and try python3 -m unittest discover. Include other offline dependencies in your image. Save to check setup and pin the image ID.",
        );
    } else {
        small(
            ui,
            "Linux checks require Git, system Python 3, bubblewrap and a systemd user session with resource limits.",
        );
    }
    field(ui, c, "checks", "Checks · 1–8 commands, one per line", 3);
    small(
        ui,
        "Example · cargo test --locked --offline. Each line runs directly with arguments, without a shell. Exit 0 passes.",
    );
    field(ui, c, "locks", "File locks · optional", 2);
    small(
        ui,
        "Check scripts and common tests are protected. Lock custom runners and fixtures yourself. Use one path per line, such as src/main.rs or docs/. Use !tests/math.rs to unlock one file. Your locks take priority.",
    );
    if docker {
        ui.colored_label(
            palette(ui.ctx()).danger,
            "Only use trusted images without secrets. Checks can read everything in the image.",
        );
        ui.colored_label(palette(ui.ctx()).danger, PRIVACY);
        return;
    }
    title(ui, "Offline dependencies");
    small(
        ui,
        "Save to detect these for matching projects. Clear an option to leave it out. Custom mappings take priority.",
    );
    let mut excluded = Vec::new();
    for (key, label) in crate::collaboration::coding::repository::OPTIONS {
        let mut include = !rows(c, "exclude").iter().any(|v| v == key);
        ui.checkbox(&mut include, label);
        if !include {
            excluded.push(key);
        }
    }
    if excluded.is_empty() {
        c.as_object_mut().unwrap().remove("exclude");
    } else {
        c["exclude"] = json!(excluded);
    }
    egui::CollapsingHeader::new("Custom dependency mounts")
        .default_open(!s(c, "deps").is_empty())
        .show(ui, |ui| {
            field(ui, c, "deps", "One ABSOLUTE_SOURCE => DEST per line", 2);
            small(ui, "Use a relative destination, @tools for a toolchain or @cargo for the Cargo cache.");
            ui.collapsing("Dependency examples", |ui| {
                ui.monospace("/opt/app/node_modules => node_modules\n/opt/app/.venv => .venv\n/opt/sdk => @tools\n/home/me/.cargo => @cargo");
            });
        });
    ui.colored_label(palette(ui.ctx()).danger, "Only mount trusted dependencies. Checks can read mounted files and expose their contents in output. Keep secrets out.");
    ui.colored_label(palette(ui.ctx()).danger, PRIVACY);
}

pub(super) const PRIVACY: &str = "The entire saved commit is in scope. Codex can receive text, including locked text, and check commands. For opaque files it sees only names and sizes. Check output is shared only for text-only projects. AgentVille stores work locally.";

// Catch common input mistakes without inspecting the host filesystem on each frame.
fn relative(path: &str) -> bool {
    !path.contains('\\')
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git"))
}

pub(super) fn validate(c: &Value) -> Result<(), String> {
    let checks = s(c, "checks");
    if !(1..=8).contains(&checks.lines().filter(|l| !l.trim().is_empty()).count()) {
        return Err("Enter one to eight check commands.".into());
    }
    crate::project_runner::validate(checks).map_err(|error| error.to_string())?;
    // Use the engine's rule parser without opening the repository.
    crate::coding_repo::project::locked(&Default::default(), s(c, "locks"))
        .map_err(|error| error.to_string())?;
    if c["runner"] == "docker" {
        if !s(c, "deps").is_empty() || c.get("detected").is_some() || c.get("exclude").is_some() {
            return Err("Remove host dependency mappings to use Docker.".into());
        }
        return crate::project_runner::docker::validate_image(s(c, "image"))
            .map_err(|e| e.to_string());
    }
    if !SUPPORTED || c.get("runner").is_some() {
        return Err(
            "Choose local Docker for Linux container checks and save the brief again.".into(),
        );
    }
    for (i, line) in s(c, "deps")
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
    {
        let valid = line.split_once("=>").is_some_and(|(source, dest)| {
            let dest = dest.trim();
            std::path::Path::new(source.trim()).is_absolute()
                && !dest.contains("=>")
                && (matches!(dest, "@tools" | "@cargo")
                    || (!dest.starts_with('@') && relative(dest)))
        });
        if !valid {
            return Err(format!(
                "Dependency {} needs an absolute source => relative destination, @tools or @cargo.",
                i + 1
            ));
        }
    }
    Ok(())
}

pub(super) fn scope(c: &Value) -> String {
    let locked = rows(c, "locked");
    let opaque = c["opaqueCount"].as_u64().unwrap_or(0);
    let mut text = format!(
        "{}\nBase · {}\nAll {} tracked files, including subfolders\nText · {}    Opaque · {} (unchanged)\n\nChecks · offline, no shell\n{}",
        s(c, "root"),
        s(c, "base"),
        c["fileCount"],
        c["fileCount"].as_u64().unwrap_or(0).saturating_sub(opaque),
        opaque,
        s(c, "checks")
    );
    if opaque > 0 {
        text.push_str("\nChecks read the original opaque files. Exit codes are shown and check output is withheld.");
    }
    if c["runner"] == "docker" {
        text.push_str(&format!("\n\nLocal Docker · {}\n{}\nFresh Linux container per check. Read-only snapshot, no network or host mounts.", s(c,"image"), s(c,"imageId")));
    } else {
        text.push_str("\n\nSystem tools · /usr/bin and /bin, including Python 3 and system Node.js and npm when installed. No network, personal home or account settings.\nRead-only dependency mounts");
        if crate::collaboration::coding::repository::dependencies(c).is_empty() {
            text.push_str(" · none");
        }
        for detected in rows(c, "detected").iter().filter_map(Value::as_str) {
            let label = match detected.rsplit_once(" => ").map(|(_, dest)| dest) {
                Some("@rustup") => "Stable Rust · cargo, rustc and native libraries",
                Some("@cargo") => "Public crates.io index and cached crates only",
                Some("node_modules") => "Node packages",
                _ => "Python packages and rebuilt launchers",
            };
            text.push_str(&format!("\nDetected · {label}\n{detected}"));
        }
    }
    for (label, key) in [
        ("Custom mounts", "deps"),
        ("Lock rules · ! requests an unlock", "locks"),
    ] {
        let value = s(c, key);
        if !value.trim().is_empty() {
            text.push_str(&format!("\n\n{label}\n{value}"));
        }
    }
    text.push_str(
        "\n\nProtected inputs · locked files cannot be edited. Review any requested unlocks.",
    );
    text.push_str(&format!("\nLocked files · {}", locked.len()));
    for file in locked.iter().filter_map(Value::as_str) {
        text.push('\n');
        text.push_str(file);
    }
    text
}

pub(super) fn review_warning(run: &Value) -> Option<String> {
    let spec = &run["brief"]["coding"];
    if spec["kind"] != "repository" {
        return None;
    }
    let unlocked: BTreeSet<_> = s(spec, "locks")
        .lines()
        .filter_map(|rule| rule.trim().strip_prefix('!'))
        .collect();
    let changed: BTreeSet<_> = s(&run["coding"], "diff")
        .lines()
        .filter_map(|line| {
            line.strip_prefix("!!! WARNING: TEST/CONFIG CHANGE: ")
                .or_else(|| {
                    line.strip_prefix("+++ b/")
                        .or_else(|| line.strip_prefix("--- a/"))
                        .filter(|path| unlocked.contains(path))
                })
        })
        .collect();
    (!changed.is_empty()).then(|| {
        format!(
            "Review changes to tests, configuration or unlocked files before applying.\n{}",
            changed.into_iter().collect::<Vec<_>>().join("\n")
        )
    })
}
