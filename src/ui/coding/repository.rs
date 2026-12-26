//! The engine resolves Git, effective locks and mounts. Keep drafts limited to user inputs.
use super::*;
use std::collections::BTreeSet;

pub(super) fn editor(ui: &mut Ui, c: &mut Value) {
    title(ui, "Repository & checks");
    small(
        ui,
        "All tracked files at HEAD, including subfolders. Up to 2,000 UTF-8 files, 256 KiB each and 8 MiB total.",
    );
    field(ui, c, "root", "Local Git repository · absolute path", 1);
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
    field(ui, c, "deps", "Dependency mounts · optional", 2);
    small(
        ui,
        "One ABSOLUTE_SOURCE => DEST per line. Use a relative destination, @tools for a toolchain or @cargo for the Cargo cache.",
    );
    ui.collapsing("Dependency examples", |ui| {
        ui.monospace("/opt/app/node_modules => node_modules\n/opt/app/.venv => .venv\n/opt/sdk => @tools\n/home/me/.cargo => @cargo");
    });
    ui.colored_label(RUST, "Only mount trusted dependencies. Checks can read mounted files and expose their contents in output. Keep secrets out.");
    ui.colored_label(RUST, PRIVACY);
}

pub(super) const PRIVACY: &str = "The entire saved commit is in scope. Codex can receive source, including locked files, and check commands and output. AgentVille stores work locally.";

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
    let mut text = format!(
        "{}\nBase · {}\nAll {} tracked files, including subfolders\n\nChecks · offline, no shell\n{}",
        s(c, "root"),
        s(c, "base"),
        c["fileCount"],
        s(c, "checks")
    );
    for (label, key) in [
        ("Dependency mounts", "deps"),
        ("Lock rules · ! requests an unlock", "locks"),
    ] {
        let value = s(c, key);
        if !value.trim().is_empty() {
            text.push_str(&format!("\n\n{label}\n{value}"));
        }
    }
    text.push_str(&format!("\n\nLocked files · {}", locked.len()));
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
